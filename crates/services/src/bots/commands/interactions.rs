//! Somebody gives a command, and the bot answers.
//!
//! The server checks what was typed and hands it to the bot, which has some time and a
//! few answers. An answer is a message like any other, or one that only whoever asked
//! sees and that is not stored.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use veyvox_domain::ids::{ConversationId, RoleId, SpaceId, UserId};
use veyvox_protocol::{ChannelKind, CreateMessage, ErrorCode, Message, Role, ServerEvent, User};
use veyvox_store::{
    Write,
    rusqlite::{Connection, OptionalExtension, params},
};

use super::{
    COLUMNS, Command,
    call::{follow, need, values},
    chat::{Chat, InChat},
    check::{Problem, length},
    definition::{CommandOption, OptionKind},
    read,
};
use crate::{
    App, Conversation, Failure, Refusal, Result,
    accounts::{ProfileRow, tokens::to_hex},
    clock,
    hub::Audience,
    messages::{MAX_LENGTH, channel::Sent},
    spaces::view::load_roles,
};

/// How long a bot can answer.
const LIFETIME_MS: i64 = 15 * 60 * 1000;
/// How long what is over is kept: until somebody gives a command after this.
const KEPT_MS: i64 = 24 * 60 * 60 * 1000;
const MAX_ANSWERS: i64 = 5;

/// `POST /interactions`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Invocation {
    /// Whose command.
    pub bot_id: String,
    /// Its name.
    pub command: String,
    /// The words after the name, for a command with subcommands.
    pub subcommand: Option<Value>,
    /// The values, by name.
    pub options: Option<Value>,
    /// Where.
    #[serde(flatten)]
    pub chat: InChat,
}

/// A command that was handed to its bot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Invoked {
    /// What the bot answers to.
    pub id: String,
    /// Until when it can.
    pub expires_at: i64,
}

/// What a bot gets.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Interaction {
    #[serde(flatten)]
    invoked: Invoked,
    command: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    subcommand: Vec<String>,
    options: Map<String, Value>,
    #[serde(skip_serializing_if = "Resolved::is_empty")]
    resolved: Resolved,
    user: User,
    #[serde(flatten)]
    place: Place,
}

/// What the ids in the options name, so that the bot does not have to ask.
#[derive(Debug, Default, Serialize)]
struct Resolved {
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    users: BTreeMap<UserId, User>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    channels: BTreeMap<ConversationId, ResolvedChannel>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    roles: BTreeMap<RoleId, Role>,
}

impl Resolved {
    fn is_empty(&self) -> bool {
        self.users.is_empty() && self.channels.is_empty() && self.roles.is_empty()
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ResolvedChannel {
    id: ConversationId,
    space_id: SpaceId,
    name: String,
    #[serde(rename = "type")]
    kind: ChannelKind,
}

/// Where a command was given.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(untagged, rename_all_fields = "camelCase")]
pub enum Place {
    /// In a channel.
    Channel {
        /// The channel.
        channel_id: ConversationId,
        /// Its space, unless the channel is gone.
        #[serde(skip_serializing_if = "Option::is_none")]
        space_id: Option<SpaceId>,
    },
    /// In a direct conversation.
    Dm {
        /// The conversation.
        dm_channel_id: ConversationId,
    },
}

/// `POST /interactions/:id/respond`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Response {
    /// The text.
    pub content: Option<String>,
    /// Files uploaded before.
    pub attachments: Vec<String>,
    /// Whether only whoever gave the command sees it.
    pub ephemeral: bool,
}

/// What became of an answer.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Answered {
    /// It is a message for everybody.
    Message(Box<Message>),
    /// It is for one person.
    Ephemeral(Box<EphemeralReply>),
}

/// An answer for one person, which nobody can read again.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct EphemeralReply {
    pub id: String,
    pub interaction_id: String,
    pub command: String,
    /// The bot.
    pub user: User,
    pub content: String,
    pub created_at: i64,
    #[serde(flatten)]
    pub place: Place,
}

/// What is stored of a command that was given.
struct Stored {
    user_id: UserId,
    conversation_id: ConversationId,
    command: String,
    expires_at: i64,
}

impl App {
    /// Hands a command to its bot.
    ///
    /// # Errors
    ///
    /// Refuses bots, whoever may not write in the chat or lacks what the command asks
    /// for, whatever does not fit the command, and with `bot_unavailable` while the bot
    /// is not connected.
    pub async fn invoke_command(&self, user_id: UserId, request: Invocation) -> Result<Invoked> {
        self.bot_limits.invocations.take(user_id)?;
        for (field, value) in [("botId", &request.bot_id), ("command", &request.command)] {
            if value.is_empty() {
                return Err(Problem::new(field, "is required").into());
            }
        }
        let account = self.facts.account(user_id).ok_or(ErrorCode::UserNotFound)?;
        // Two bots could go on answering each other.
        if account.is_bot {
            return Err(ErrorCode::BotsCannotInvokeCommands.into());
        }

        let chat = self.chat_to_write_in(user_id, &request.chat)?;
        let bot_id = request
            .bot_id
            .parse()
            .ok()
            .filter(|id| chat.bots(self).contains(id))
            .ok_or(ErrorCode::BotNotFound)?;

        let app = self.clone();
        self.store
            .write(move |write| app.store_invocation(write, user_id, bot_id, &chat, &request))
            .await
    }

    fn store_invocation(
        &self,
        write: &mut Write<'_>,
        user_id: UserId,
        bot_id: UserId,
        chat: &Chat,
        request: &Invocation,
    ) -> Result<Invoked> {
        let command = find(write, bot_id, &request.command)?.ok_or(ErrorCode::CommandNotFound)?;
        let leaf = follow(&command.options, request.subcommand.as_ref())?;
        let needed = command.required_permissions.unwrap_or_default() | leaf.needed;
        need(chat.held(self, user_id), needed)?;

        let mut resolved = Resolved::default();
        let options = values(leaf.options, request.options.as_ref(), |option, id| {
            self.look_up(write, user_id, chat, option, id, &mut resolved)
        })?;
        if !self.hub.is_connected(bot_id) {
            return Err(ErrorCode::BotUnavailable.into());
        }

        let now = clock::now();
        let invoked = Invoked {
            id: to_hex(&rand::random::<[u8; 16]>()),
            expires_at: now + LIFETIME_MS,
        };
        write.execute(
            "DELETE FROM interactions WHERE expires_at < ?1",
            [now - KEPT_MS],
        )?;
        write.execute(
            "INSERT INTO interactions (id, bot_id, user_id, conversation_id, command, options, created_at, expires_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                invoked.id,
                bot_id,
                user_id,
                chat.id(),
                command.name,
                Value::Object(options.clone()).to_string(),
                now,
                invoked.expires_at
            ],
        )?;

        let user = ProfileRow::load(write, user_id)?.ok_or(ErrorCode::UserNotFound)?;
        let interaction = Interaction {
            invoked: invoked.clone(),
            command: command.name,
            subcommand: leaf.path,
            options,
            resolved,
            user: user.view(&self.presence),
            place: Place::of(chat),
        };
        let interaction = to_value(&interaction)?;
        self.announce(
            write,
            Audience::User(bot_id),
            ServerEvent::InteractionCreated { interaction },
        );
        Ok(invoked)
    }

    /// Finds what an id in an option names, or says why it names nothing in this chat.
    /// Whatever somebody may not know of is as if it was not there.
    fn look_up(
        &self,
        connection: &Connection,
        user_id: UserId,
        chat: &Chat,
        option: &CommandOption,
        id: &str,
        resolved: &mut Resolved,
    ) -> Result<Option<String>> {
        if option.kind == OptionKind::User {
            let profile = match id.parse().ok().filter(|id| chat.has(*id)) {
                Some(id) => ProfileRow::load(connection, id)?,
                None => None,
            };
            let user = profile.map(|profile| profile.view(&self.presence));
            let Some(user) = user.filter(|user| !user.is_deleted) else {
                return Ok(Some("must be a member of this chat".to_owned()));
            };
            resolved.users.insert(user.id, user);
            return Ok(None);
        }

        let Chat::Channel(space, _) = chat else {
            let kind = option.kind.name();
            return Ok(Some(format!("a {kind} can only be chosen in a space")));
        };
        if option.kind == OptionKind::Role {
            let role = load_roles(connection, space.id)?
                .into_iter()
                .find(|role| role.id.to_string() == id);
            let Some(role) = role else {
                return Ok(Some("must be a role of this space".to_owned()));
            };
            resolved.roles.insert(role.id, role);
            return Ok(None);
        }

        let is_admin = self.facts.is_admin(user_id);
        let id = id
            .parse()
            .ok()
            .filter(|id| space.channels.contains_key(id) && space.can_view(*id, user_id, is_admin));
        let channel = match id {
            Some(id) => load_channel(connection, id, space.id)?,
            None => None,
        };
        let Some(channel) = channel else {
            return Ok(Some("must be a channel of this space".to_owned()));
        };
        if let Some(kinds) = &option.channel_types
            && !kinds.contains(&channel.kind)
        {
            let kinds: Vec<_> = kinds.iter().map(|kind| name_of(*kind)).collect();
            let reason = format!("must be a channel of type {}", kinds.join(" or "));
            return Ok(Some(reason));
        }
        resolved.channels.insert(channel.id, channel);
        Ok(None)
    }

    /// Answers a command, for the bot it was given to.
    ///
    /// # Errors
    ///
    /// Refuses with `bot_account_required`, `interaction_not_found`,
    /// `interaction_expired` or `interaction_responses_exceeded`, and whatever would be
    /// refused as a message.
    pub async fn answer_command(
        &self,
        bot_id: UserId,
        id: String,
        response: Response,
    ) -> Result<Answered> {
        self.need_bot(bot_id)?;
        let interaction = self
            .store
            .read({
                let id = id.clone();
                move |connection| load(connection, &id, bot_id)
            })
            .await?
            .ok_or(ErrorCode::InteractionNotFound)?;
        if interaction.expires_at <= clock::now() {
            return Err(ErrorCode::InteractionExpired.into());
        }

        if response.ephemeral {
            let content = check_ephemeral(response)?;
            self.count_answer(id.clone()).await?;
            return self.whisper(bot_id, id, interaction, content).await;
        }

        // Counted before, so that many at once cannot be more than allowed.
        self.count_answer(id.clone()).await?;
        let sent = self.send_answer(bot_id, &interaction, response).await;
        if sent.is_err() {
            self.uncount_answer(id).await?;
        }
        sent
    }

    async fn count_answer(&self, id: String) -> Result<()> {
        self.store
            .write(move |write| {
                let counted = write.execute(
                    "UPDATE interactions SET responses = responses + 1 \
                     WHERE id = ?1 AND responses < ?2 AND expires_at > ?3",
                    (id, MAX_ANSWERS, clock::now()),
                )?;
                if counted == 0 {
                    return Err(ErrorCode::InteractionResponsesExceeded.into());
                }
                Ok::<_, Failure>(())
            })
            .await
    }

    async fn uncount_answer(&self, id: String) -> Result<()> {
        self.store
            .write(move |write| {
                write.execute(
                    "UPDATE interactions SET responses = responses - 1 WHERE id = ?1",
                    [id],
                )?;
                Ok::<_, Failure>(())
            })
            .await
    }

    async fn send_answer(
        &self,
        bot_id: UserId,
        interaction: &Stored,
        response: Response,
    ) -> Result<Answered> {
        let id = interaction.conversation_id;
        let message = CreateMessage {
            content: response.content,
            attachments: response.attachments,
            reply_to_id: None,
            client_id: None,
        };
        let sent = match self.facts.conversation(id) {
            Some(Conversation::Channel(..)) => self.send_message(bot_id, id, message).await?,
            Some(Conversation::Dm(_)) => self.send_dm(bot_id, id, message).await?,
            None => return Err(ErrorCode::ChannelNotFound.into()),
        };
        let (Sent::Now(message) | Sent::Before(message)) = sent;
        Ok(Answered::Message(message))
    }

    /// Tells an answer to whoever gave the command, and to nobody else.
    async fn whisper(
        &self,
        bot_id: UserId,
        id: String,
        interaction: Stored,
        content: String,
    ) -> Result<Answered> {
        let conversation_id = interaction.conversation_id;
        let place = match self.facts.conversation(conversation_id) {
            Some(Conversation::Dm(_)) => Place::Dm {
                dm_channel_id: conversation_id,
            },
            Some(Conversation::Channel(space, _)) => Place::Channel {
                channel_id: conversation_id,
                space_id: Some(space.id),
            },
            None => Place::Channel {
                channel_id: conversation_id,
                space_id: None,
            },
        };
        let reply = EphemeralReply {
            id: to_hex(&rand::random::<[u8; 12]>()),
            interaction_id: id,
            command: interaction.command,
            user: self.view_account(bot_id).await?,
            content,
            created_at: clock::now(),
            place,
        };

        let event = ServerEvent::InteractionEphemeral {
            reply: to_value(&reply)?,
        };
        self.hub.tell(interaction.user_id, &event);
        Ok(Answered::Ephemeral(Box::new(reply)))
    }
}

impl Place {
    fn of(chat: &Chat) -> Self {
        match chat {
            Chat::Channel(space, id) => Self::Channel {
                channel_id: *id,
                space_id: Some(space.id),
            },
            Chat::Dm(dm) => Self::Dm {
                dm_channel_id: dm.id,
            },
        }
    }
}

const fn name_of(kind: ChannelKind) -> &'static str {
    match kind {
        ChannelKind::Text => "text",
        ChannelKind::Voice => "voice",
    }
}

fn to_value(value: &impl Serialize) -> Result<Value> {
    serde_json::to_value(value).map_err(|error| Failure::Broken(error.to_string()))
}

/// The text of an answer for one person, which has nothing else.
fn check_ephemeral(response: Response) -> Result<String> {
    if !response.attachments.is_empty() {
        let reason = "not allowed in an ephemeral answer";
        return Err(Problem::new("attachments", reason).into());
    }
    let content = response
        .content
        .filter(|content| !content.trim().is_empty())
        .ok_or(ErrorCode::MessageEmpty)?;
    if length(&content) > MAX_LENGTH {
        return Err(Refusal::new(ErrorCode::ContentTooLong)
            .with("max", MAX_LENGTH)
            .into());
    }
    Ok(content)
}

fn find(connection: &Connection, bot_id: UserId, name: &str) -> Result<Option<Command>> {
    let command = connection
        .prepare_cached(&format!(
            "SELECT {COLUMNS} FROM bot_commands WHERE bot_id = ?1 AND name = ?2"
        ))?
        .query_row((bot_id, name), read)
        .optional()?;
    Ok(command)
}

fn load(connection: &Connection, id: &str, bot_id: UserId) -> Result<Option<Stored>> {
    let interaction = connection
        .prepare_cached(
            "SELECT user_id, conversation_id, command, expires_at FROM interactions \
             WHERE id = ?1 AND bot_id = ?2 AND conversation_id IS NOT NULL",
        )?
        .query_row((id, bot_id), |row| {
            Ok(Stored {
                user_id: row.get(0)?,
                conversation_id: row.get(1)?,
                command: row.get(2)?,
                expires_at: row.get(3)?,
            })
        })
        .optional()?;
    Ok(interaction)
}

fn load_channel(
    connection: &Connection,
    id: ConversationId,
    space_id: SpaceId,
) -> Result<Option<ResolvedChannel>> {
    let channel = connection
        .prepare_cached("SELECT name, type FROM channels WHERE id = ?1 AND space_id = ?2")?
        .query_row((id, space_id), |row| {
            let kind: String = row.get(1)?;
            Ok(ResolvedChannel {
                id,
                space_id,
                name: row.get(0)?,
                kind: if kind == "voice" {
                    ChannelKind::Voice
                } else {
                    ChannelKind::Text
                },
            })
        })
        .optional()?;
    Ok(channel)
}
