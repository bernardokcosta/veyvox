//! Making, changing and deleting a channel.

use serde::{Deserialize, Serialize};
use veyvox_domain::{
    ids::{CategoryId, ConversationId, SpaceId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::{Channel, ChannelKind, ErrorCode, Patch, ServerEvent};
use veyvox_store::{
    StoreError, Write,
    rusqlite::{Connection, params},
};

use super::{text, visibility::channels_for};
use crate::{
    App, Failure, Refusal, Result, clock,
    hub::Audience,
    spaces::view::{load_channel, load_channels},
};

/// Audio qualities of a voice channel, in kbit/s.
const BITRATES: [i64; 3] = [64, 128, 256];

/// `POST /spaces/{id}/channels`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct CreateChannel {
    #[serde(default)]
    pub name: String,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub topic: Option<String>,
    pub category_id: Option<CategoryId>,
}

/// `PATCH /channels/{id}`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct EditChannel {
    pub name: Option<String>,
    pub topic: Patch<String>,
    pub position: Option<i64>,
    pub category_id: Patch<CategoryId>,
    pub voice_bitrate_kbps: Option<i64>,
}

/// Who is listed next to a channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Viewers {
    /// The channel.
    pub channel_id: ConversationId,
    /// Everybody who can be in it.
    pub user_ids: Vec<UserId>,
}

impl App {
    /// The channels of a space that somebody sees.
    ///
    /// # Errors
    ///
    /// Refuses with `space_not_found` or `not_space_member`.
    pub async fn list_channels(&self, user_id: UserId, id: SpaceId) -> Result<Vec<Channel>> {
        let space = self.space_for(user_id, id)?;
        let is_admin = self.facts.is_admin(user_id);

        self.store
            .read(move |connection| {
                let channels = load_channels(connection, &space)?;
                Ok(channels_for(&channels, &space, user_id, is_admin))
            })
            .await
    }

    /// Everybody in the space who can see a text channel, or enter a voice channel.
    ///
    /// # Errors
    ///
    /// Refuses with `channel_not_found` or `missing_permission`.
    pub fn channel_viewers(&self, user_id: UserId, id: ConversationId) -> Result<Viewers> {
        let space = self.channel_with(user_id, id, Permissions::VIEW_CHANNEL)?;
        let is_voice = space
            .channels
            .get(&id)
            .is_some_and(|channel| channel.kind == ChannelKind::Voice);
        let needed = if is_voice {
            Permissions::VIEW_CHANNEL | Permissions::CONNECT
        } else {
            Permissions::VIEW_CHANNEL
        };

        let mut user_ids: Vec<_> = space
            .members
            .keys()
            .copied()
            .filter(|member| {
                space
                    .permissions_in(id, *member, self.facts.is_admin(*member))
                    .allows(needed)
            })
            .collect();
        user_ids.sort_unstable();
        Ok(Viewers {
            channel_id: id,
            user_ids,
        })
    }

    /// Makes a channel, after all others.
    ///
    /// # Errors
    ///
    /// Refuses without the permission, and a name, kind, topic or category that is not
    /// all right.
    pub async fn create_channel(
        &self,
        user_id: UserId,
        space_id: SpaceId,
        request: CreateChannel,
    ) -> Result<Channel> {
        self.space_with(user_id, space_id, Permissions::MANAGE_CHANNELS)?;
        if request.name.is_empty() {
            return Err(ErrorCode::ChannelNameRequired.into());
        }
        let name = text::channel_name(&request.name)?;
        let kind = match request.kind.as_deref() {
            Some("text") => ChannelKind::Text,
            Some("voice") => ChannelKind::Voice,
            _ => return Err(ErrorCode::ChannelTypeInvalid.into()),
        };
        let topic = match request.topic {
            Some(topic) => text::topic(&topic)?,
            None => None,
        };

        let app = self.clone();
        let mut channel = self
            .store
            .write(move |write| {
                let space = app.space_with(user_id, space_id, Permissions::MANAGE_CHANNELS)?;
                if let Some(category_id) = request.category_id {
                    check_category(write, space_id, category_id)?;
                }

                let id = app.ids.next(ConversationId::new);
                let new = NewChannel {
                    id,
                    space_id,
                    category_id: request.category_id,
                    name: &name,
                    kind,
                    topic: topic.as_deref(),
                };
                new.insert(write)?;

                app.refresh_visibility(write, &space, &[id])?;
                load_channel(write, &space, id)?
                    .ok_or_else(|| Failure::from(ErrorCode::ChannelNotFound))
            })
            .await?;

        // Only now do the facts have the channel.
        channel.my_permissions = self
            .facts
            .space(space_id)
            .map(|space| space.permissions_in(channel.id, user_id, self.facts.is_admin(user_id)));
        Ok(channel)
    }

    /// Changes a channel.
    ///
    /// # Errors
    ///
    /// Refuses with `channel_not_found`, without the permission, and values that are
    /// not all right.
    pub async fn edit_channel(
        &self,
        user_id: UserId,
        id: ConversationId,
        request: EditChannel,
    ) -> Result<Channel> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let space = app.channel_with(user_id, id, Permissions::MANAGE_CHANNELS)?;
                let mut channel =
                    load_channel(write, &space, id)?.ok_or(ErrorCode::ChannelNotFound)?;
                if request.is_empty() {
                    return Err(ErrorCode::NoFieldsToUpdate.into());
                }

                request.apply(write, &mut channel)?;
                write.execute(
                    "UPDATE channels SET name = ?2, topic = ?3, position = ?4, category_id = ?5, \
                     voice_bitrate_kbps = coalesce(?6, voice_bitrate_kbps) WHERE id = ?1",
                    params![
                        id,
                        channel.name,
                        channel.topic,
                        channel.position,
                        channel.category_id,
                        channel.voice_bitrate_kbps
                    ],
                )?;

                app.refresh_visibility(write, &space, &[id])?;
                Ok::<_, Failure>(channel)
            })
            .await
    }

    /// Deletes a channel with everything in it.
    ///
    /// # Errors
    ///
    /// Refuses with `channel_not_found` or `missing_permission`.
    pub async fn delete_channel(&self, user_id: UserId, id: ConversationId) -> Result<()> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let space_id = app
                    .channel_with(user_id, id, Permissions::MANAGE_CHANNELS)?
                    .id;
                let files = files_in(write, id)?;

                write.execute("DELETE FROM read_states WHERE conversation_id = ?1", [id])?;
                write.execute(
                    "UPDATE spaces SET afk_channel_id = NULL WHERE afk_channel_id = ?1",
                    [id],
                )?;
                if write.execute("DELETE FROM channels WHERE id = ?1", [id])? == 0 {
                    return Err(ErrorCode::ChannelNotFound.into());
                }
                app.discard_files(write, files)?;

                // While the facts still know who sees it.
                let voice = app.clone();
                write.after_commit(move || voice.voice_channel_deleted(id));
                app.announce(
                    write,
                    Audience::Channel(id),
                    ServerEvent::ChannelDeleted {
                        channel_id: id,
                        space_id,
                    },
                );
                app.facts.refresh_space(write, space_id)
            })
            .await
    }
}

impl EditChannel {
    const fn is_empty(&self) -> bool {
        self.name.is_none()
            && self.position.is_none()
            && self.voice_bitrate_kbps.is_none()
            && !self.topic.is_change()
            && !self.category_id.is_change()
    }

    fn apply(self, connection: &Connection, channel: &mut Channel) -> Result<()> {
        if let Some(name) = self.name {
            channel.name = text::channel_name(&name)?;
        }
        if let Some(topic) = self.topic.change() {
            channel.topic = match topic {
                Some(topic) => text::topic(&topic)?,
                None => None,
            };
        }
        if let Some(position) = self.position {
            channel.position = text::position(position)?;
        }
        if let Some(bitrate) = self.voice_bitrate_kbps {
            check_bitrate(channel.kind, bitrate)?;
            channel.voice_bitrate_kbps = Some(bitrate);
        }
        if let Some(category_id) = self.category_id.change() {
            if let Some(category_id) = category_id {
                check_category(connection, channel.space_id, category_id)?;
            }
            channel.category_id = category_id;
        }
        Ok(())
    }
}

struct NewChannel<'a> {
    id: ConversationId,
    space_id: SpaceId,
    category_id: Option<CategoryId>,
    name: &'a str,
    kind: ChannelKind,
    topic: Option<&'a str>,
}

impl NewChannel<'_> {
    fn insert(&self, write: &Write<'_>) -> Result<(), StoreError> {
        let kind = match self.kind {
            ChannelKind::Text => "text",
            ChannelKind::Voice => "voice",
        };

        write.execute(
            "INSERT INTO conversations (id, kind) VALUES (?1, 'channel')",
            [self.id],
        )?;
        write.execute(
            "INSERT INTO channels (id, space_id, category_id, name, type, topic, position, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, \
                     (SELECT coalesce(max(position), -1) + 1 FROM channels WHERE space_id = ?2), ?7)",
            params![
                self.id,
                self.space_id,
                self.category_id,
                self.name,
                kind,
                self.topic,
                clock::now()
            ],
        )?;
        Ok(())
    }
}

fn check_bitrate(kind: ChannelKind, bitrate: i64) -> Result<()> {
    if kind == ChannelKind::Text {
        return Err(ErrorCode::VoiceBitrateTextChannel.into());
    }
    if BITRATES.contains(&bitrate) {
        return Ok(());
    }

    let allowed: Vec<_> = BITRATES.iter().map(i64::to_string).collect();
    Err(Refusal::new(ErrorCode::VoiceBitrateInvalid)
        .with("allowed", allowed.join(", "))
        .into())
}

/// Refuses a category of another space, or none at all.
fn check_category(connection: &Connection, space_id: SpaceId, id: CategoryId) -> Result<()> {
    let is_there: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM channel_categories WHERE id = ?1 AND space_id = ?2)",
        (id, space_id),
        |row| row.get(0),
    )?;
    if is_there {
        return Ok(());
    }
    Err(Refusal::new(ErrorCode::CategoryNotInSpace)
        .with("id", id.to_string())
        .into())
}

/// The files that go with a channel: what is attached to its messages, and the
/// pictures of its webhooks. Those may be on another server.
fn files_in(connection: &Connection, id: ConversationId) -> Result<Vec<String>> {
    let files = connection
        .prepare(
            "SELECT filename FROM attachments \
             WHERE message_id IN (SELECT id FROM messages WHERE conversation_id = ?1) \
             UNION SELECT avatar FROM webhooks WHERE channel_id = ?1 AND avatar NOT LIKE 'http%' \
             UNION SELECT avatar FROM webhook_messages \
             WHERE message_id IN (SELECT id FROM messages WHERE conversation_id = ?1) \
               AND avatar NOT LIKE 'http%'",
        )?
        .query_map([id], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(files)
}
