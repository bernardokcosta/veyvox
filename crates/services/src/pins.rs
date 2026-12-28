//! Pinned messages, in channels and direct conversations.

use serde::Serialize;
use serde_json::json;
use veyvox_domain::{
    ids::{ConversationId, ItemId, MessageId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::{ChannelKind, ErrorCode, Message, MessageKind, ServerEvent};
use veyvox_store::{
    Write,
    rusqlite::{self, Connection, OptionalExtension, Row, params},
};

use crate::{
    App, Conversation, Failure, Refusal, Result, clock,
    facts::Dm,
    hub::Audience,
    messages::view::{MessageRow, MessageViews},
};

/// So many messages of a conversation can be pinned.
const MAX_PINS: i64 = 50;

/// Which kind of conversation a request names. An id of the other kind names nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(missing_docs, reason = "the names say it")]
pub enum PinBoard {
    Channel(ConversationId),
    Dm(ConversationId),
}

/// That a message is pinned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Pin {
    pub id: ItemId,
    /// The channel or the direct conversation.
    pub channel_id: ConversationId,
    pub message_id: MessageId,
    pub pinned_by_id: Option<UserId>,
    pub created_at: i64,
}

/// A pin with its message.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PinnedMessage {
    /// The pin.
    #[serde(flatten)]
    pub pin: Pin,
    /// The message, without what surrounds it.
    pub message: Message,
}

/// What is pinned in a conversation.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pins {
    /// Oldest pin first.
    pub pins: Vec<PinnedMessage>,
    /// Until when the reader saw them.
    pub seen_at: Option<i64>,
}

/// What came of pinning a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pinned {
    /// It is new.
    Now(Pin),
    /// It was pinned already.
    Before(Pin),
}

impl App {
    /// The pinned messages of a conversation.
    ///
    /// # Errors
    ///
    /// Refuses who cannot read it.
    pub async fn pins(&self, user_id: UserId, board: PinBoard) -> Result<Pins> {
        self.check_pin_reader(user_id, board)?;

        let (app, id) = (self.clone(), board.id());
        self.store
            .read(move |connection| {
                let is_dm = matches!(board, PinBoard::Dm(_));
                let mut views = MessageViews::new(connection, &app.presence, is_dm);
                let pins = connection
                    .prepare_cached(&format!(
                        "SELECT {PIN_COLUMNS} FROM pins WHERE conversation_id = ?1 ORDER BY created_at, id"
                    ))?
                    .query_map([id], read_pin)?
                    .collect::<Result<Vec<_>, _>>()?;

                let pins = pins
                    .into_iter()
                    .map(|pin| {
                        let row = MessageRow::load(connection, pin.message_id)?
                            .ok_or(ErrorCode::MessageNotFound)?;
                        let message = views.alone(row)?;
                        Ok(PinnedMessage { pin, message })
                    })
                    .collect::<Result<_>>()?;
                Ok(Pins {
                    pins,
                    seen_at: seen_at(connection, user_id, id)?,
                })
            })
            .await
    }

    /// Pins a message, and writes into the conversation that it happened.
    ///
    /// # Errors
    ///
    /// Refuses who may not, a message that is not there or was not written by anybody,
    /// more than 50 pins, and too many at once.
    pub async fn pin_message(
        &self,
        user_id: UserId,
        board: PinBoard,
        message_id: MessageId,
    ) -> Result<Pinned> {
        let app = self.clone();
        self.store
            .write(move |write| {
                app.check_pinner(user_id, board)?;
                let id = board.id();
                let message = MessageRow::load(write, message_id)?
                    .filter(|message| message.conversation_id == id)
                    .ok_or(ErrorCode::MessageNotFound)?;
                if let Some(pin) = find_pin(write, id, message_id)? {
                    return Ok(Pinned::Before(pin));
                }
                if message.kind == MessageKind::System {
                    return Err(ErrorCode::ValidationFailed.into());
                }
                let count: i64 = write.query_row(
                    "SELECT count(*) FROM pins WHERE conversation_id = ?1",
                    [id],
                    |row| row.get(0),
                )?;
                if count >= MAX_PINS {
                    return Err(Refusal::new(ErrorCode::PinLimitReached)
                        .with("max", MAX_PINS)
                        .into());
                }
                app.pins.take(user_id)?;

                app.insert_pin(write, user_id, board, message_id)
                    .map(Pinned::Now)
            })
            .await
    }

    fn insert_pin(
        &self,
        write: &mut Write<'_>,
        user_id: UserId,
        board: PinBoard,
        message_id: MessageId,
    ) -> Result<Pin> {
        let id = board.id();
        let content = json!({ "event": "message_pinned", "messageId": message_id });
        let notice = self.write_system_message(write, id, user_id, content.to_string())?;
        if let PinBoard::Dm(_) = board {
            // Everything written in a direct conversation is unread, but not this.
            write.execute(
                "INSERT INTO dm_pin_notices (message_id) VALUES (?1)",
                [notice.id],
            )?;
        }

        let pin = Pin {
            id: self.ids.next(ItemId::new),
            channel_id: id,
            message_id,
            pinned_by_id: Some(user_id),
            created_at: notice.created_at,
        };
        write.execute(
            "INSERT INTO pins (id, conversation_id, message_id, pinned_by_id, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![pin.id, id, message_id, user_id, pin.created_at],
        )?;

        let event = ServerEvent::MessagePinned {
            channel_id: id,
            message_id,
            pinned_by_id: pin.pinned_by_id,
            created_at: pin.created_at,
            system_message: notice,
        };
        self.announce(write, board.audience(), event);
        Ok(pin)
    }

    /// Unpins a message.
    ///
    /// # Errors
    ///
    /// Refuses with `pin_not_found`, and in a channel anybody who neither pinned it nor
    /// manages messages.
    pub async fn unpin_message(
        &self,
        user_id: UserId,
        board: PinBoard,
        message_id: MessageId,
    ) -> Result<()> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let id = board.id();
                match board {
                    PinBoard::Channel(_) => {
                        app.check_text_channel(id)?;
                        app.channel_with(user_id, id, Permissions::VIEW_CHANNEL)?;
                        let pin = find_pin(write, id, message_id)?.ok_or(ErrorCode::PinNotFound)?;
                        if pin.pinned_by_id != Some(user_id) {
                            app.channel_with(user_id, id, Permissions::MANAGE_MESSAGES)?;
                        }
                    }
                    PinBoard::Dm(_) => app.check_pinner(user_id, board)?,
                }

                let deleted = write.execute(
                    "DELETE FROM pins WHERE conversation_id = ?1 AND message_id = ?2",
                    (id, message_id),
                )?;
                if deleted == 0 {
                    return Err(ErrorCode::PinNotFound.into());
                }
                let event = ServerEvent::MessageUnpinned {
                    channel_id: id,
                    message_id,
                };
                app.announce(write, board.audience(), event);
                Ok::<_, Failure>(())
            })
            .await
    }

    /// Somebody saw the pins made until `seen_at`. Returns what is stored, which never
    /// goes back and is never in the future.
    ///
    /// # Errors
    ///
    /// Refuses a time before all others, and who cannot read the conversation.
    pub async fn see_pins(&self, user_id: UserId, board: PinBoard, until: i64) -> Result<i64> {
        if until < 0 {
            return Err(ErrorCode::ValidationFailed.into());
        }
        self.check_pin_reader(user_id, board)?;

        let (app, id) = (self.clone(), board.id());
        self.store
            .write(move |write| {
                let seen_at: i64 = write.query_row(
                    "INSERT INTO pin_read_states (user_id, conversation_id, seen_at) VALUES (?1, ?2, ?3) \
                     ON CONFLICT DO UPDATE SET seen_at = max(seen_at, excluded.seen_at) RETURNING seen_at",
                    (user_id, id, until.min(clock::now())),
                    |row| row.get(0),
                )?;
                let event = ServerEvent::PinsAck {
                    channel_id: id,
                    seen_at,
                };
                app.announce(write, Audience::User(user_id), event);
                Ok::<_, Failure>(seen_at)
            })
            .await
    }

    fn check_pin_reader(&self, user_id: UserId, board: PinBoard) -> Result<()> {
        match board {
            PinBoard::Channel(id) => {
                self.check_text_channel(id)?;
                self.channel_with(
                    user_id,
                    id,
                    Permissions::VIEW_CHANNEL | Permissions::READ_MESSAGE_HISTORY,
                )?;
            }
            PinBoard::Dm(id) => {
                self.dm_of(user_id, id)?;
            }
        }
        Ok(())
    }

    fn check_pinner(&self, user_id: UserId, board: PinBoard) -> Result<()> {
        match board {
            PinBoard::Channel(id) => {
                self.check_text_channel(id)?;
                self.channel_with(user_id, id, Permissions::MANAGE_MESSAGES)?;
            }
            PinBoard::Dm(id) => {
                let dm = self.dm_of(user_id, id)?;
                if self.is_abandoned(&dm, user_id) {
                    return Err(ErrorCode::RecipientDeleted.into());
                }
            }
        }
        Ok(())
    }

    /// Voice channels have no pins.
    fn check_text_channel(&self, id: ConversationId) -> Result<()> {
        match self.facts.conversation(id) {
            Some(Conversation::Channel(_, ChannelKind::Text)) => Ok(()),
            _ => Err(ErrorCode::ChannelNotFound.into()),
        }
    }

    fn dm_of(&self, user_id: UserId, id: ConversationId) -> Result<std::sync::Arc<Dm>> {
        self.facts
            .dm(id)
            .filter(|dm| dm.is_member(user_id))
            .ok_or_else(|| ErrorCode::NotDmMember.into())
    }
}

impl PinBoard {
    const fn id(self) -> ConversationId {
        match self {
            Self::Channel(id) | Self::Dm(id) => id,
        }
    }

    const fn audience(self) -> Audience {
        match self {
            Self::Channel(id) => Audience::Channel(id),
            Self::Dm(id) => Audience::Dm(id),
        }
    }
}

const PIN_COLUMNS: &str = "id, conversation_id, message_id, pinned_by_id, created_at";

fn read_pin(row: &Row<'_>) -> rusqlite::Result<Pin> {
    Ok(Pin {
        id: row.get(0)?,
        channel_id: row.get(1)?,
        message_id: row.get(2)?,
        pinned_by_id: row.get(3)?,
        created_at: row.get(4)?,
    })
}

fn find_pin(
    connection: &Connection,
    id: ConversationId,
    message_id: MessageId,
) -> Result<Option<Pin>> {
    let pin = connection
        .prepare_cached(&format!(
            "SELECT {PIN_COLUMNS} FROM pins WHERE conversation_id = ?1 AND message_id = ?2"
        ))?
        .query_row((id, message_id), read_pin)
        .optional()?;
    Ok(pin)
}

fn seen_at(connection: &Connection, user_id: UserId, id: ConversationId) -> Result<Option<i64>> {
    let seen_at = connection
        .prepare_cached(
            "SELECT seen_at FROM pin_read_states WHERE user_id = ?1 AND conversation_id = ?2",
        )?
        .query_row((user_id, id), |row| row.get(0))
        .optional()?;
    Ok(seen_at)
}
