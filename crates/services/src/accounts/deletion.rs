//! The end of an account. What it said goes with it, and its row stays with
//! nothing in it, so that what others wrote to it still has somebody it was for.

use serde::Deserialize;
use serde_json::json;
use veyvox_domain::ids::{ConversationId, SpaceId, UserId};
use veyvox_protocol::{ErrorCode, ServerEvent};
use veyvox_store::{
    Write,
    rusqlite::{self, Connection, params},
};

use super::{ProfileRow, tokens::new_secret};
use crate::{App, Failure, Refusal, Result, hub::Audience};

/// `DELETE /users/@me`.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct DeleteAccount {
    pub username: String,
    pub password: String,
}

/// Rows that are only about the account. Everything with a foreign key to it that
/// cascades is not here because the row of the account stays.
const OWN_ROWS: [&str; 27] = [
    "DELETE FROM game_player_stats WHERE user_id = ?1",
    "DELETE FROM game_round_participants WHERE user_id = ?1",
    "DELETE FROM game_icons WHERE user_id = ?1",
    "DELETE FROM space_members WHERE user_id = ?1",
    "DELETE FROM member_roles WHERE user_id = ?1",
    "DELETE FROM friends WHERE user_id = ?1 OR friend_id = ?1",
    "DELETE FROM friend_requests WHERE from_id = ?1 OR to_id = ?1",
    "DELETE FROM read_states WHERE user_id = ?1",
    "DELETE FROM pin_read_states WHERE user_id = ?1",
    "DELETE FROM notification_settings WHERE user_id = ?1",
    "DELETE FROM reactions WHERE user_id = ?1",
    "DELETE FROM space_folders WHERE user_id = ?1",
    "DELETE FROM user_space_layout WHERE user_id = ?1",
    "DELETE FROM sidebar_dms WHERE user_id = ?1",
    "DELETE FROM push_subscriptions WHERE user_id = ?1",
    "DELETE FROM message_bookmarks WHERE user_id = ?1",
    "DELETE FROM message_send_keys WHERE user_id = ?1",
    "DELETE FROM personal_stickers WHERE user_id = ?1",
    "DELETE FROM sticker_packs WHERE scope_type = 'user' AND creator_id = ?1",
    "DELETE FROM bot_tokens WHERE bot_id = ?1",
    "DELETE FROM bot_commands WHERE bot_id = ?1",
    "DELETE FROM interactions WHERE user_id = ?1 OR bot_id = ?1",
    "DELETE FROM bans WHERE user_id = ?1",
    "DELETE FROM join_requests WHERE user_id = ?1",
    "DELETE FROM voice_restrictions WHERE user_id = ?1",
    "DELETE FROM channel_overrides WHERE target_type = 'member' AND target_id = ?1",
    "DELETE FROM category_overrides WHERE target_type = 'member' AND target_id = ?1",
];

/// Where others are told who did something.
const MENTIONED: [&str; 4] = [
    "UPDATE bans SET banned_by = NULL WHERE banned_by = ?1",
    "UPDATE voice_restrictions SET moderator_id = NULL WHERE moderator_id = ?1",
    "UPDATE bot_seat_restrictions SET moderator_id = NULL WHERE moderator_id = ?1",
    "UPDATE join_requests SET decided_by = NULL WHERE decided_by = ?1",
];

/// Conversations in which nobody is left but the account.
const ABANDONED: &str = "SELECT dm_channel_id FROM dm_members AS own WHERE user_id = ?1 AND NOT EXISTS ( \
    SELECT 1 FROM dm_members JOIN users ON users.id = dm_members.user_id \
    WHERE dm_channel_id = own.dm_channel_id AND dm_members.user_id <> ?1 AND users.is_deleted = 0)";

/// Files that go with the account: its pictures, those of its messages and
/// bookmarks, and whatever is in conversations nobody is left in.
const FILES: &str = "SELECT avatar FROM users WHERE id = ?1 AND avatar IS NOT NULL \
    UNION SELECT banner FROM users WHERE id = ?1 AND banner IS NOT NULL \
    UNION SELECT filename FROM attachments WHERE message_id IN (SELECT id FROM messages WHERE user_id = ?1) \
    UNION SELECT filename FROM attachments WHERE message_id IN (SELECT id FROM messages WHERE conversation_id IN ({abandoned})) \
    UNION SELECT filename FROM bookmark_attachments WHERE filename IS NOT NULL \
        AND bookmark_id IN (SELECT id FROM message_bookmarks WHERE user_id = ?1)";

impl App {
    /// Deletes somebody's own account.
    ///
    /// # Errors
    ///
    /// Refuses until they typed their name and password, and while they own spaces.
    pub async fn delete_own_account(&self, user_id: UserId, request: DeleteAccount) -> Result<()> {
        if request.username.is_empty() {
            return Err(ErrorCode::UsernameConfirmationRequired.into());
        }
        let account = self.facts.account(user_id).ok_or(ErrorCode::UserNotFound)?;
        if account.username != request.username {
            return Err(ErrorCode::UsernameConfirmationMismatch.into());
        }
        if !self.is_password(user_id, request.password).await? {
            return Err(ErrorCode::AccountDeletionPasswordIncorrect.into());
        }

        self.delete_account(user_id).await
    }

    /// Deletes an account and the bots it owns.
    ///
    /// # Errors
    ///
    /// Refuses with `account_deletion_blocked_owned_spaces`, and names them, and with
    /// `last_admin_cannot_be_demoted` if nobody could administer the instance then.
    pub async fn delete_account(&self, user_id: UserId) -> Result<()> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let owned = owned_spaces(write, user_id)?;
                if !owned.is_empty() {
                    let owned: Vec<_> = owned.iter().map(|(id, name)| json!({ "id": id, "name": name })).collect();
                    let refusal = Refusal::new(ErrorCode::AccountDeletionBlockedOwnedSpaces);
                    return Err(refusal.with("ownedSpaces", owned).into());
                }

                if is_last_admin(write, user_id)? {
                    return Err(ErrorCode::LastAdminCannotBeDemoted.into());
                }

                let bots: Vec<UserId> = write
                    .prepare_cached("SELECT id FROM users WHERE bot_owner_id = ?1 AND is_bot = 1 AND is_deleted = 0")?
                    .query_map([user_id], |row| row.get(0))?
                    .collect::<Result<_, _>>()?;
                for bot in bots {
                    app.erase(write, bot)?;
                }
                app.erase(write, user_id)
            })
            .await
    }

    /// Leaves nothing of an account but its row.
    pub(crate) fn erase(&self, write: &mut Write<'_>, user_id: UserId) -> Result<()> {
        let acquaintances: Vec<_> = self.facts.acquaintances(user_id).into_iter().collect();
        let files: Vec<String> = write
            .prepare(&FILES.replace("{abandoned}", ABANDONED))?
            .query_map([user_id], |row| row.get(0))?
            .collect::<Result<_, _>>()?;

        self.leave_every_dm(write, user_id)?;
        self.leave_every_space(write, user_id)?;
        for sql in OWN_ROWS.iter().chain(&MENTIONED) {
            write.execute(sql, [user_id])?;
        }
        write.execute("DELETE FROM messages WHERE user_id = ?1", [user_id])?;

        write.execute(
            "UPDATE users SET username = ?2, password_hash = ?3, display_name = NULL, avatar = NULL, banner = NULL, \
             bio = NULL, bot_activity = NULL, custom_status = NULL, accent_color = NULL, avatar_color = NULL, \
             is_deleted = 1, is_admin = 0 WHERE id = ?1",
            params![user_id, format!("!deleted:{user_id}"), new_secret()],
        )?;
        self.discard_files(write, files)?;

        self.facts.refresh_account(write, user_id)?;
        for friend in self.facts.friends_of(user_id) {
            self.facts.set_friends(write, user_id, friend, false);
        }
        if let Some(left) = ProfileRow::load(write, user_id)? {
            let event = ServerEvent::UserUpdated {
                user: left.view(&self.presence),
            };
            self.announce(write, Audience::Users(acquaintances), event);
        }

        let app = self.clone();
        write.after_commit(move || app.sign_out(user_id));
        Ok(())
    }

    fn leave_every_space(&self, write: &mut Write<'_>, user_id: UserId) -> Result<()> {
        for space in self.facts.spaces_of(user_id) {
            self.remove_member(write, space.id, user_id)?;
        }
        Ok(())
    }

    /// A group goes on without the account, with another owner if it was theirs. A
    /// conversation of two stays for the other one. Nobody left: it goes.
    fn leave_every_dm(&self, write: &mut Write<'_>, user_id: UserId) -> Result<()> {
        let abandoned: Vec<ConversationId> = write
            .prepare(ABANDONED)?
            .query_map([user_id], |row| row.get(0))?
            .collect::<Result<_, rusqlite::Error>>()?;
        for id in &abandoned {
            write.execute("DELETE FROM dm_channels WHERE id = ?1", [id])?;
        }

        write.execute(
            "DELETE FROM dm_members WHERE user_id = ?1 AND dm_channel_id IN \
             (SELECT id FROM dm_channels WHERE owner_id IS NOT NULL)",
            [user_id],
        )?;
        for dm in self.facts.dms_of(user_id) {
            if dm.owner_id == Some(user_id) && !abandoned.contains(&dm.id) {
                write.execute(
                    "UPDATE dm_channels SET owner_id = (SELECT user_id FROM dm_members JOIN users ON users.id = user_id \
                     WHERE dm_channel_id = ?1 AND users.is_deleted = 0 ORDER BY user_id LIMIT 1) WHERE id = ?1",
                    [dm.id],
                )?;
                let new_owner_id = write.query_row(
                    "SELECT owner_id FROM dm_channels WHERE id = ?1",
                    [dm.id],
                    |row| row.get(0),
                )?;
                let event = ServerEvent::DmOwnerUpdated {
                    dm_channel_id: dm.id,
                    new_owner_id,
                };
                self.announce(write, Audience::Dm(dm.id), event);
            }
            if dm.is_group() {
                let event = ServerEvent::DmMemberRemoved {
                    dm_channel_id: dm.id,
                    user_id,
                };
                self.announce(write, Audience::Dm(dm.id), event);
            }
            self.facts.refresh_dm(write, dm.id)?;
        }
        Ok::<_, Failure>(())
    }
}

fn owned_spaces(write: &Write<'_>, user_id: UserId) -> Result<Vec<(SpaceId, String)>> {
    let owned = write
        .prepare_cached("SELECT id, name FROM spaces WHERE owner_id = ?1 ORDER BY id")?
        .query_map([user_id], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_, _>>()?;
    Ok(owned)
}

/// Whether somebody is the only person who administers the instance.
pub(crate) fn is_last_admin(connection: &Connection, user_id: UserId) -> Result<bool> {
    let is_last = connection
        .prepare_cached(
            "SELECT count(*) = 1 AND max(id) = ?1 FROM users WHERE is_admin = 1 AND is_deleted = 0 AND is_bot = 0",
        )?
        .query_row([user_id], |row| row.get::<_, Option<bool>>(0))?;
    Ok(is_last.unwrap_or_default())
}
