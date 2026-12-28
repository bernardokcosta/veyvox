//! Opening a conversation with somebody, the list of open ones, and closing one.

use sha2::{Digest, Sha256};
use veyvox_domain::ids::{ConversationId, UserId};
use veyvox_protocol::{DmChannel, ErrorCode, ServerEvent};
use veyvox_store::{
    StoreError, Write,
    rusqlite::{Connection, OptionalExtension},
};

use super::view::load_dm;
use crate::{
    App, Failure, Result,
    accounts::{ProfileRow, tokens::to_hex},
    clock,
    facts::Dm,
    hub::Audience,
};

/// How many characters of the hash make a pair key.
const PAIR_KEY_LENGTH: usize = 32;

/// A conversation somebody opened.
#[derive(Debug, Clone, PartialEq)]
pub struct Opened {
    /// The conversation.
    pub channel: DmChannel,
    /// Whether there was none before.
    pub is_new: bool,
}

impl App {
    /// The conversations on somebody's list, the one with the newest message first.
    ///
    /// # Errors
    ///
    /// Fails if they cannot be read.
    pub async fn list_dms(&self, user_id: UserId) -> Result<Vec<DmChannel>> {
        let app = self.clone();
        self.store
            .read(move |connection| {
                let mut channels = Vec::new();
                for dm in app.facts.dms_of(user_id) {
                    if dm.is_open_for(user_id) && !dm.is_deleted {
                        channels.extend(load_dm(connection, &app.presence, &dm)?);
                    }
                }

                let changed_at = |channel: &DmChannel| {
                    let newest = channel.last_message.as_ref();
                    newest.map_or(channel.created_at, |message| message.created_at)
                };
                channels.sort_by_key(|channel| std::cmp::Reverse(changed_at(channel)));
                Ok::<_, Failure>(channels)
            })
            .await
    }

    /// Opens the conversation of `user_id` with `other_id`, which is made if there is
    /// none. The other one hears of it with the first message.
    ///
    /// # Errors
    ///
    /// Refuses with `user_not_found` or `cannot_dm_self`.
    pub async fn open_dm(&self, user_id: UserId, other_id: UserId) -> Result<Opened> {
        if user_id == other_id {
            return Err(ErrorCode::CannotDmSelf.into());
        }

        let app = self.clone();
        self.store
            .write(move |write| {
                // The conversation with a deleted account can still be read.
                ProfileRow::load(write, other_id)?.ok_or(ErrorCode::UserNotFound)?;

                let (dm, is_new) = app.open_pair(write, user_id, other_id)?;
                Ok::<_, Failure>(Opened {
                    channel: app.view_dm(write, dm.id)?,
                    is_new,
                })
            })
            .await
    }

    /// The conversation of two people, open for `user_id`. There is one writer, so two
    /// people who open it at once get the same.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be stored.
    pub(crate) fn open_pair(
        &self,
        write: &mut Write<'_>,
        user_id: UserId,
        other_id: UserId,
    ) -> Result<(Dm, bool)> {
        let key = pair_key(user_id, other_id);
        let (id, is_new) = match find_pair(write, &key, user_id, other_id)? {
            Some(id) => (id, false),
            None => (self.insert_pair(write, &key)?, true),
        };

        write.execute(
            "INSERT INTO dm_members (dm_channel_id, user_id, closed) VALUES (?1, ?2, 0) \
             ON CONFLICT DO UPDATE SET closed = 0",
            (id, user_id),
        )?;
        write.execute(
            "INSERT INTO dm_members (dm_channel_id, user_id, closed) VALUES (?1, ?2, 1) ON CONFLICT DO NOTHING",
            (id, other_id),
        )?;
        self.facts.refresh_dm(write, id)?;

        let dm = Dm::load(write, id)?.ok_or(ErrorCode::DmNotFound)?;
        if dm.members.len() != 2 {
            return Err(Failure::Broken(format!(
                "the conversation {id} of two people has {} members",
                dm.members.len()
            )));
        }
        Ok((dm, is_new))
    }

    fn insert_pair(&self, write: &Write<'_>, key: &str) -> Result<ConversationId, StoreError> {
        let id = self.ids.next(ConversationId::new);
        write.execute(
            "INSERT INTO conversations (id, kind) VALUES (?1, 'dm')",
            [id],
        )?;
        write.execute(
            "INSERT INTO dm_channels (id, pair_key, created_at) VALUES (?1, ?2, ?3)",
            (id, key, clock::now()),
        )?;
        Ok(id)
    }

    /// Takes a conversation off somebody's list, until a message comes. They stay in it.
    ///
    /// # Errors
    ///
    /// Refuses with `not_dm_member`.
    pub async fn close_dm(&self, user_id: UserId, id: ConversationId) -> Result<()> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let closed = write.execute(
                    "UPDATE dm_members SET closed = 1 WHERE dm_channel_id = ?1 AND user_id = ?2",
                    (id, user_id),
                )?;
                if closed == 0 {
                    return Err(Failure::from(ErrorCode::NotDmMember));
                }

                app.facts.refresh_dm(write, id)?;
                let event = ServerEvent::DmChannelClosed { dm_channel_id: id };
                app.announce(write, Audience::User(user_id), event);
                Ok(())
            })
            .await
    }
}

/// The conversation of two people. One from before pairs had a key gets it now.
fn find_pair(
    write: &Write<'_>,
    key: &str,
    one: UserId,
    other: UserId,
) -> Result<Option<ConversationId>> {
    let keyed = write
        .prepare_cached("SELECT id FROM dm_channels WHERE pair_key = ?1")?
        .query_row([key], |row| row.get(0))
        .optional()?;
    if keyed.is_some() {
        return Ok(keyed);
    }

    let unkeyed = find_unkeyed_pair(write, one, other)?;
    if let Some(id) = unkeyed {
        write.execute(
            "UPDATE dm_channels SET pair_key = ?2 WHERE id = ?1",
            (id, key),
        )?;
    }
    Ok(unkeyed)
}

fn find_unkeyed_pair(
    connection: &Connection,
    one: UserId,
    other: UserId,
) -> Result<Option<ConversationId>> {
    let found = connection
        .prepare_cached(
            "SELECT id FROM dm_channels WHERE pair_key IS NULL AND owner_id IS NULL AND deleted_at IS NULL \
             AND id IN (SELECT dm_channel_id FROM dm_members WHERE user_id = ?1) \
             AND id IN (SELECT dm_channel_id FROM dm_members WHERE user_id = ?2) \
             AND (SELECT count(*) FROM dm_members WHERE dm_channel_id = dm_channels.id) = 2 \
             ORDER BY id LIMIT 1",
        )?
        .query_row((one, other), |row| row.get(0))
        .optional()?;
    Ok(found)
}

/// What only the conversation of these two has. The ids are sorted as text, as they
/// were when they were stored as text.
fn pair_key(one: UserId, other: UserId) -> String {
    let mut ids = [one.to_string(), other.to_string()];
    ids.sort_unstable();

    let mut key = to_hex(&Sha256::digest(ids.join(":")));
    key.truncate(PAIR_KEY_LENGTH);
    key
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pair_has_the_key_it_had_before() {
        let (one, other) = (UserId::new(9), UserId::new(10));

        // The start of `printf 10:9 | sha256sum`: "10" sorts before "9" as text.
        assert_eq!(pair_key(one, other), "e6b24a3608db0093dd9f6c0e777ab031");
        assert_eq!(pair_key(other, one), pair_key(one, other));
    }
}
