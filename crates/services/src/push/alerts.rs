//! Whom something concerns, by the rule of the clients (`packages/shared/src/messageAlerts.ts`):
//! a browser is told exactly what the open client would have told, and nothing of a
//! channel its owner cannot read.

use serde_json::json;
use veyvox_domain::{
    ids::{ConversationId, SpaceId, UserId},
    mentions::{Mentions, Reader},
    permissions::Permissions,
};
use veyvox_protocol::{Author, AuthorId, Message, NotificationLevel};
use veyvox_store::rusqlite::{Connection, OptionalExtension};

use super::{
    DIRECT, FRIEND, Happened, IN_A_SPACE, about_call,
    outbox::Notification,
    text::{name_of, short_name, shown},
};
use crate::{App, Conversation, Result, clock, facts::Space, notification_settings::Alerts};

/// Shown for somebody without a name.
const NOBODY: &str = "?";
const READ: Permissions = Permissions::VIEW_CHANNEL.union(Permissions::READ_MESSAGE_HISTORY);

/// People, and what they are told.
type Alert = (Vec<UserId>, Notification);

impl App {
    /// Whom something concerns and what they are told, or `None` if it is nobody.
    pub(super) fn alert(
        &self,
        connection: &Connection,
        happened: Happened,
    ) -> Result<Option<Alert>> {
        match happened {
            Happened::Message(message) => {
                let id = message.place.channel_id;
                match self.facts.conversation(id) {
                    Some(Conversation::Channel(space, _)) => {
                        self.about_message(connection, &message, &space)
                    }
                    Some(Conversation::Dm(_)) => self.about_direct_message(connection, &message),
                    None => Ok(None),
                }
            }
            Happened::FriendRequest { to, from } => {
                if !can_be_told(connection, to)? {
                    return Ok(None);
                }
                let tag = format!("friend:{from}");
                let name = shown_name(connection, from, None)?;
                let json =
                    json!({ "v": 1, "kind": "friend_request", "tag": tag, "fromName": name });
                let notification = Notification {
                    json: json.to_string(),
                    tag,
                    delivery: FRIEND,
                };
                Ok(Some((vec![to], notification)))
            }
            Happened::Call {
                id,
                caller,
                declined,
                is_missed,
            } => {
                let mut people = self.others(connection, id, Some(caller))?;
                people.retain(|user_id| !declined.contains(user_id));
                if people.is_empty() {
                    return Ok(None);
                }
                let caller = shown_name(connection, caller, None)?;
                Ok(Some((people, about_call(id, &caller, is_missed))))
            }
        }
    }

    fn about_message(
        &self,
        connection: &Connection,
        message: &Message,
        space: &Space,
    ) -> Result<Option<Alert>> {
        let id = message.place.channel_id;
        let people = self.alerted(connection, message, space)?;
        if people.is_empty() {
            return Ok(None);
        }

        let names: Option<(String, String)> = connection
            .prepare_cached(
                "SELECT channels.name, spaces.name FROM channels JOIN spaces ON spaces.id = channels.space_id \
                 WHERE channels.id = ?1",
            )?
            .query_row([id], |row| Ok((row.get(0)?, row.get(1)?)))
            .optional()?;
        let Some((channel, space_name)) = names else {
            return Ok(None);
        };
        let names = Names {
            space_id: Some(space.id),
            channel: Some(channel),
            space: Some(space_name),
        };
        let notification = about(connection, message, &names)?;
        Ok(Some((people, notification)))
    }

    /// Those in a space whom a message alerts and who can read it.
    fn alerted(
        &self,
        connection: &Connection,
        message: &Message,
        space: &Space,
    ) -> Result<Vec<UserId>> {
        let id = message.place.channel_id;
        let author = author_of(message);
        // What the message was allowed to mention, and not what its text says.
        let mentions = Mentions {
            users: message
                .content
                .as_deref()
                .map_or_default(Mentions::parse)
                .users,
            roles: message.mention_role_ids.iter().flatten().copied().collect(),
            everyone: message.mention_everyone.unwrap_or_default(),
        };

        let now = clock::now();
        let mut alerted = Vec::new();
        for user_id in subscribed_in(connection, space.id)? {
            if Some(user_id) == author || !space.members.contains_key(&user_id) {
                continue;
            }
            let alerts = Alerts::load(connection, user_id, space.id, id, now)?;
            let is_meant = || {
                mentions.reach(&Reader {
                    user_id,
                    roles: space.roles_of(user_id),
                    is_owner: space.owner_id == user_id,
                    suppresses_everyone: alerts.suppresses_everyone,
                    suppresses_roles: alerts.suppresses_roles,
                })
            };
            let wants_it = !alerts.is_muted
                && match alerts.level {
                    NotificationLevel::All => true,
                    NotificationLevel::Mentions => is_meant(),
                    NotificationLevel::Nothing => false,
                };
            let can_read = || {
                space
                    .permissions_in(id, user_id, self.facts.is_admin(user_id))
                    .allows(READ)
            };
            if wants_it && can_read() {
                alerted.push(user_id);
            }
        }
        Ok(alerted)
    }

    fn about_direct_message(
        &self,
        connection: &Connection,
        message: &Message,
    ) -> Result<Option<Alert>> {
        let id = message.place.channel_id;
        let people = self.others(connection, id, author_of(message))?;
        if people.is_empty() {
            return Ok(None);
        }

        // Only a group has a name.
        let name: Option<String> = connection
            .prepare_cached(
                "SELECT iif(owner_id IS NULL, NULL, name) FROM dm_channels WHERE id = ?1",
            )?
            .query_row([id], |row| row.get(0))
            .optional()?
            .flatten();
        let names = Names {
            space_id: None,
            channel: name.filter(|name| !name.is_empty()),
            space: None,
        };
        let notification = about(connection, message, &names)?;
        Ok(Some((people, notification)))
    }

    /// Everybody in a direct conversation but one, as far as they can be told.
    fn others(
        &self,
        connection: &Connection,
        id: ConversationId,
        except: Option<UserId>,
    ) -> Result<Vec<UserId>> {
        let Some(dm) = self.facts.dm(id).filter(|dm| !dm.is_deleted) else {
            return Ok(Vec::new());
        };
        let mut others = Vec::new();
        for user_id in dm.member_ids().filter(|member| Some(*member) != except) {
            if can_be_told(connection, user_id)? {
                others.push(user_id);
            }
        }
        Ok(others)
    }
}

/// Where a message is, in words.
struct Names {
    space_id: Option<SpaceId>,
    channel: Option<String>,
    space: Option<String>,
}

fn about(connection: &Connection, message: &Message, names: &Names) -> Result<Notification> {
    let id = message.place.channel_id;
    let author = match (author_of(message), &message.user) {
        (Some(user_id), _) => shown_name(connection, user_id, names.space_id)?,
        (None, Author::Webhook(user)) => short_name(user.display_name.as_deref().unwrap_or(NOBODY)),
        (None, Author::Account(_)) => NOBODY.to_owned(),
    };
    let shown = shown(
        connection,
        message.content.as_deref(),
        &message.embeds,
        names.space_id,
    )?;

    let tag = format!("msg:{id}");
    let json = json!({
        "v": 1,
        "kind": "message",
        "tag": tag,
        "id": message.id,
        "channelId": id,
        "spaceId": names.space_id,
        "authorName": author,
        "channelName": names.channel.as_deref().map(short_name),
        "spaceName": names.space.as_deref().map(short_name),
        "text": shown.text,
        "sticker": shown.is_sticker,
    });
    Ok(Notification {
        json: json.to_string(),
        tag,
        delivery: if names.space_id.is_some() {
            IN_A_SPACE
        } else {
            DIRECT
        },
    })
}

const fn author_of(message: &Message) -> Option<UserId> {
    match message.user_id {
        AuthorId::Account(user_id) => Some(user_id),
        AuthorId::Webhook(_) => None,
    }
}

fn shown_name(
    connection: &Connection,
    user_id: UserId,
    space_id: Option<SpaceId>,
) -> Result<String> {
    let name = name_of(connection, user_id, space_id)?;
    Ok(short_name(name.as_deref().unwrap_or(NOBODY)))
}

/// Whether somebody has a browser to tell and does not want to be left alone.
const CAN_BE_TOLD: &str = "users.chosen_status <> 'dnd' AND EXISTS (SELECT 1 FROM push_subscriptions \
    WHERE push_subscriptions.user_id = users.id AND expires_at > ?2)";

fn can_be_told(connection: &Connection, user_id: UserId) -> Result<bool> {
    let can_be = connection
        .prepare_cached(&format!(
            "SELECT EXISTS (SELECT 1 FROM users WHERE id = ?1 AND {CAN_BE_TOLD})"
        ))?
        .query_row((user_id, clock::now()), |row| row.get(0))?;
    Ok(can_be)
}

/// Everybody in a space who can be told. Starts from the browsers, of which there are
/// far fewer than members in a large space.
fn subscribed_in(connection: &Connection, space_id: SpaceId) -> Result<Vec<UserId>> {
    let people = connection
        .prepare_cached(
            "SELECT DISTINCT push_subscriptions.user_id FROM push_subscriptions \
             CROSS JOIN space_members ON space_members.space_id = ?1 AND space_members.user_id = push_subscriptions.user_id \
             CROSS JOIN users ON users.id = push_subscriptions.user_id \
             WHERE push_subscriptions.expires_at > ?2 AND users.chosen_status <> 'dnd'",
        )?
        .query_map((space_id, clock::now()), |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(people)
}
