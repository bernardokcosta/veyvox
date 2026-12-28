//! Coming into a space and going out of it, whatever the way.

use veyvox_domain::{
    ids::{SpaceId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::{ErrorCode, Member, ServerEvent};
use veyvox_store::{Write, rusqlite::Connection};

use super::{
    access::{existing, kept_roles},
    view::{load_members, load_roles},
};
use crate::{App, Failure, Result, clock, hub::Audience, presence::Presence};

/// What is only about somebody being in the space. A person who comes back has their
/// roles and overrides again.
const OF_A_MEMBER: [&str; 3] = [
    "DELETE FROM space_members WHERE space_id = ?1 AND user_id = ?2",
    "DELETE FROM voice_restrictions WHERE space_id = ?1 AND user_id = ?2",
    "DELETE FROM read_states WHERE user_id = ?2 AND conversation_id IN (SELECT id FROM channels WHERE space_id = ?1)",
];

/// A bot leaves nothing behind.
const OF_A_BOT: [&str; 4] = [
    "DELETE FROM member_roles WHERE space_id = ?1 AND user_id = ?2",
    "DELETE FROM bot_seat_restrictions WHERE bot_id = ?2 \
     AND channel_id IN (SELECT id FROM channels WHERE space_id = ?1)",
    "DELETE FROM channel_overrides WHERE target_type = 'member' AND target_id = ?2 \
     AND channel_id IN (SELECT id FROM channels WHERE space_id = ?1)",
    "DELETE FROM category_overrides WHERE target_type = 'member' AND target_id = ?2 \
     AND category_id IN (SELECT id FROM channel_categories WHERE space_id = ?1)",
];

impl App {
    /// Puts somebody into a space and tells everybody there, them included. The caller
    /// has checked that the space exists and that they may come in.
    ///
    /// # Errors
    ///
    /// Refuses with `already_member`.
    pub fn add_member(
        &self,
        write: &mut Write<'_>,
        space_id: SpaceId,
        user_id: UserId,
    ) -> Result<Member> {
        let added = write.execute(
            "INSERT INTO space_members (space_id, user_id, joined_at) VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING",
            (space_id, user_id, clock::now()),
        )?;
        if added == 0 {
            return Err(ErrorCode::AlreadyMember.into());
        }

        let roles = kept_roles(write, space_id, user_id)?;
        self.facts.set_member(write, space_id, user_id, Some(roles));

        let member = load_member(write, &self.presence, space_id, user_id)?;
        let event = ServerEvent::MemberJoined {
            space_id,
            member: member.clone(),
        };
        self.announce(write, Audience::Space(space_id), event);
        self.check_voice(write, space_id);
        Ok(member)
    }

    /// Takes somebody out of a space. Everybody there hears it, they as well, and it is
    /// the last they hear of the space. With a bot goes everything that was set for it
    /// there, its managed role included. The caller has checked who may do this.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be stored.
    pub fn remove_member(
        &self,
        write: &mut Write<'_>,
        space_id: SpaceId,
        user_id: UserId,
    ) -> Result<()> {
        for sql in OF_A_MEMBER {
            write.execute(sql, (space_id, user_id))?;
        }
        let event = ServerEvent::MemberLeft { space_id, user_id };
        self.announce(write, Audience::Space(space_id), event);

        let is_bot = self
            .facts
            .account(user_id)
            .is_some_and(|account| account.is_bot);
        if !is_bot {
            self.facts.set_member(write, space_id, user_id, None);
            self.check_voice(write, space_id);
            return Ok(());
        }

        for sql in OF_A_BOT {
            write.execute(sql, (space_id, user_id))?;
        }
        let had_role = self.delete_managed_role(write, space_id, user_id)?;
        self.facts.refresh_space(write, space_id)?;
        if had_role {
            self.announce_access(write, space_id);
        } else {
            self.check_voice(write, space_id);
        }
        Ok(())
    }

    /// Everybody in a space, for one of them.
    ///
    /// # Errors
    ///
    /// Refuses with `space_not_found` or `not_space_member`.
    pub async fn list_members(&self, user_id: UserId, space_id: SpaceId) -> Result<Vec<Member>> {
        self.space_for(user_id, space_id)?;

        let app = self.clone();
        self.store
            .read(move |connection| {
                let roles = load_roles(connection, space_id)?;
                load_members(connection, &app.presence, space_id, &roles, None)
            })
            .await
    }

    /// Leaves a space, or kicks somebody else.
    ///
    /// # Errors
    ///
    /// Refuses the owner, somebody who is not there, and to kick without the
    /// permission or somebody who does not rank below.
    pub async fn leave_or_kick(
        &self,
        user_id: UserId,
        space_id: SpaceId,
        target: UserId,
    ) -> Result<()> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let space = existing(write, space_id)?;
                if target == user_id {
                    if space.owner_id == user_id {
                        return Err(ErrorCode::SpaceOwnerCannotLeave.into());
                    }
                } else {
                    app.need(&space, user_id, Permissions::KICK_MEMBERS)?;
                }
                if !space.members.contains_key(&target) {
                    return Err(ErrorCode::MemberNotFound.into());
                }
                if space.owner_id == target {
                    return Err(ErrorCode::CannotTargetOwner.into());
                }
                let own = app.standing_of(write, &space, user_id)?;
                if target != user_id && !own.can_act_on(app.standing_of(write, &space, target)?) {
                    return Err(ErrorCode::RoleHierarchy.into());
                }

                app.remove_member(write, space_id, target)?;
                Ok::<_, Failure>(())
            })
            .await
    }
}

/// One member as clients get them.
pub(super) fn load_member(
    connection: &Connection,
    presence: &Presence,
    space_id: SpaceId,
    user_id: UserId,
) -> Result<Member> {
    let roles = load_roles(connection, space_id)?;
    load_members(connection, presence, space_id, &roles, Some(user_id))?
        .pop()
        .ok_or_else(|| ErrorCode::MemberNotFound.into())
}
