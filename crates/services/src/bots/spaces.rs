//! Which spaces a bot is in.

use serde::{Deserialize, Serialize};
use veyvox_domain::{
    ids::{SpaceId, UserId},
    permissions::{Permissions, check_role_change},
};
use veyvox_protocol::ErrorCode;

use super::{
    is_own_bot, need_own_bot,
    profile::{Bot, parse_defined},
};
use crate::{
    App, Failure, Refusal, Result,
    spaces::{access::unheld, bans::is_banned},
};

/// A space as the owner of a bot sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BotSpace {
    /// The space.
    pub id: SpaceId,
    /// Its name.
    pub name: String,
    /// Its picture.
    pub icon: Option<String>,
    /// Whether the bot is there already.
    pub bot_is_member: bool,
}

/// `POST /bots/:id/spaces`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AddBot {
    /// Where to.
    pub space_id: String,
    /// What the bot may do there, of what it asks for. Left out: all of it that
    /// whoever adds it may give.
    pub permissions: Option<String>,
}

impl App {
    /// The spaces somebody can add their bot to, and all it is in: whoever manages a
    /// space can add a bot without asking its owner, who should know.
    ///
    /// # Errors
    ///
    /// Refuses with `bots_native_only` or `bot_not_found`.
    pub async fn bot_spaces(&self, owner_id: UserId, bot_id: UserId) -> Result<Vec<BotSpace>> {
        self.need_person(owner_id)?;
        let is_admin = self.facts.is_admin(owner_id);
        let managed = self.facts.spaces_of(owner_id).into_iter().filter(|space| {
            space
                .permissions(owner_id, is_admin)
                .allows(Permissions::MANAGE_SPACE)
        });
        let mut ids: Vec<_> = managed.map(|space| space.id).collect();
        for space in self.facts.spaces_of(bot_id) {
            if !ids.contains(&space.id) {
                ids.push(space.id);
            }
        }

        self.store
            .read(move |connection| {
                need_own_bot(connection, owner_id, bot_id)?;
                let mut statement = connection.prepare_cached(
                    "SELECT id, name, icon, \
                       EXISTS (SELECT 1 FROM space_members WHERE space_id = spaces.id AND user_id = ?2) \
                     FROM spaces WHERE id = ?1",
                )?;
                let mut spaces = Vec::with_capacity(ids.len());
                for id in ids {
                    let mut rows = statement.query((id, bot_id))?;
                    // One that was deleted a moment ago is not there any more.
                    if let Some(row) = rows.next()? {
                        spaces.push(BotSpace {
                            id: row.get(0)?,
                            name: row.get(1)?,
                            icon: row.get(2)?,
                            bot_is_member: row.get(3)?,
                        });
                    }
                }
                Ok(spaces)
            })
            .await
    }

    /// Adds a bot, whoever its owner is, to a space, with a role of its own for what
    /// it may do there.
    ///
    /// # Errors
    ///
    /// Refuses with `bots_native_only`, `bot_not_found`, `space_not_found`,
    /// `missing_permission`, `user_banned` or `already_member`, and permissions that
    /// the bot does not ask for or that whoever adds it does not have.
    pub async fn add_bot(&self, user_id: UserId, bot_id: UserId, request: AddBot) -> Result<()> {
        self.need_person(user_id)?;
        self.bot_limits.memberships.take(user_id)?;

        let app = self.clone();
        self.store
            .write(move |write| {
                let bot = Bot::load(write, bot_id)?.ok_or(ErrorCode::BotNotFound)?;
                if request.space_id.is_empty() {
                    return Err(Refusal::new(ErrorCode::ValidationFailed)
                        .with("field", "spaceId")
                        .with("reason", "is required")
                        .into());
                }
                let space_id = request
                    .space_id
                    .parse()
                    .map_err(|_| ErrorCode::SpaceNotFound)?;
                let space = app.space_in(write, user_id, space_id, Permissions::MANAGE_SPACE)?;
                if is_banned(write, space_id, bot_id)? {
                    return Err(ErrorCode::UserBanned.into());
                }
                if space.members.contains_key(&bot_id) {
                    return Err(ErrorCode::AlreadyMember.into());
                }

                let held = space.permissions(user_id, app.facts.is_admin(user_id));
                let granted = match request.permissions {
                    Some(sent) => check_grant(bot.requested_permissions, held, &sent)?,
                    None => grantable(bot.requested_permissions, held),
                };
                app.add_member(write, space_id, bot_id)?;
                if !granted.is_empty() {
                    app.create_managed_role(write, space_id, bot_id, granted)?;
                }
                Ok::<_, Failure>(())
            })
            .await
    }

    /// Takes a bot out of a space, for its owner or whoever manages the space.
    ///
    /// # Errors
    ///
    /// Refuses with `bots_native_only`, `bot_not_found`, `space_not_found`,
    /// `missing_permission`, `member_not_found` or `cannot_target_owner`.
    pub async fn remove_bot(
        &self,
        user_id: UserId,
        bot_id: UserId,
        space_id: SpaceId,
    ) -> Result<()> {
        self.need_person(user_id)?;
        self.bot_limits.memberships.take(user_id)?;

        let app = self.clone();
        self.store
            .write(move |write| {
                Bot::load(write, bot_id)?.ok_or(ErrorCode::BotNotFound)?;
                let needed = if is_own_bot(write, user_id, bot_id)? {
                    Permissions::empty()
                } else {
                    Permissions::MANAGE_SPACE
                };
                let space = app.space_in(write, user_id, space_id, needed)?;
                if !space.members.contains_key(&bot_id) {
                    return Err(ErrorCode::MemberNotFound.into());
                }
                if space.owner_id == bot_id {
                    return Err(ErrorCode::CannotTargetOwner.into());
                }

                app.remove_member(write, space_id, bot_id)
            })
            .await
    }
}

/// What a bot asks for that somebody with `held` may give.
fn grantable(requested: Permissions, held: Permissions) -> Permissions {
    requested
        .iter()
        .filter(|permission| check_role_change(held, Permissions::empty(), *permission).is_ok())
        .collect()
}

fn check_grant(requested: Permissions, held: Permissions, sent: &str) -> Result<Permissions> {
    let granted = parse_defined(sent).ok_or(ErrorCode::PermissionsInvalid)?;
    if !requested.contains(granted) {
        return Err(ErrorCode::BotPermissionsNotRequested.into());
    }
    check_role_change(held, Permissions::empty(), granted).map_err(unheld)?;
    Ok(granted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_manager_gives_only_what_they_have_themselves() {
        let requested = Permissions::KICK_MEMBERS | Permissions::SEND_MESSAGES;
        let held = Permissions::MANAGE_SPACE | Permissions::SEND_MESSAGES;

        assert_eq!(grantable(requested, held), Permissions::SEND_MESSAGES);
        // What an administrator has once it is resolved.
        assert_eq!(grantable(requested, Permissions::all()), requested);
    }
}
