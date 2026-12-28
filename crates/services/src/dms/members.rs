//! Who is in a group: adding, leaving, removing, and handing it over.

use veyvox_domain::ids::{ConversationId, UserId};
use veyvox_protocol::{DmChannel, ErrorCode, ServerEvent};
use veyvox_store::Write;

use super::{
    MAX_MEMBERS, check_may_add, group_of, live_account, own_group,
    system::{Removal, SystemEvent},
};
use crate::{App, Failure, Refusal, Result, accounts::ProfileRow, clock, facts::Dm, hub::Audience};

impl App {
    /// Adds a friend or an own bot to a group. Everybody in it can.
    ///
    /// # Errors
    ///
    /// Refuses whoever is not in the group, and somebody who is no friend, is in it
    /// already, or for whom there is no room.
    pub async fn add_to_group(
        &self,
        user_id: UserId,
        id: ConversationId,
        added_id: UserId,
    ) -> Result<DmChannel> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let dm = group_of(write, id, user_id)?;
                let account = live_account(write, added_id)?.ok_or(ErrorCode::UserNotFound)?;
                check_may_add(write, user_id, &account)?;
                if dm.is_member(added_id) {
                    return Err(ErrorCode::AlreadyMember.into());
                }
                if dm.members.len() >= MAX_MEMBERS {
                    return Err(Refusal::new(ErrorCode::GroupDmTooManyMembers)
                        .with("max", MAX_MEMBERS)
                        .into());
                }

                write.execute(
                    "INSERT INTO dm_members (dm_channel_id, user_id) VALUES (?1, ?2)",
                    (id, added_id),
                )?;
                app.facts.refresh_dm(write, id)?;

                let mut members: Vec<_> = dm.member_ids().collect();
                let event = SystemEvent::MemberAdded {
                    target_user_id: added_id,
                    target_display_name: account.shown_name().to_owned(),
                };
                let user = account.view(&app.presence);
                app.announce(
                    write,
                    Audience::Users(members.clone()),
                    ServerEvent::DmMemberAdded {
                        dm_channel_id: id,
                        user,
                    },
                );

                let channel = app.view_dm(write, id)?;
                app.announce(
                    write,
                    Audience::User(added_id),
                    ServerEvent::DmChannelCreated {
                        dm_channel: channel.clone(),
                    },
                );

                members.push(added_id);
                app.note(write, id, user_id, &event, &members)?;
                let call = app.clone();
                write.after_commit(move || call.show_call_to(id, added_id));
                Ok::<_, Failure>(channel)
            })
            .await
    }

    /// Leaves a group. If its owner does, the one after them runs it; if nobody is
    /// left, it is deleted.
    ///
    /// # Errors
    ///
    /// Refuses with `dm_not_found`, `not_dm_member` or `dm_not_group`.
    pub async fn leave_group(&self, user_id: UserId, id: ConversationId) -> Result<()> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let dm = group_of(write, id, user_id)?;
                app.take_out(write, &dm, user_id, user_id, Removal::Leave)
            })
            .await
    }

    /// Removes somebody from a group, which its owner can.
    ///
    /// # Errors
    ///
    /// Refuses with `dm_owner_only`, `owner_cannot_kick_self` or
    /// `target_not_dm_member`, and like [`App::leave_group`].
    pub async fn remove_from_group(
        &self,
        user_id: UserId,
        id: ConversationId,
        removed_id: UserId,
    ) -> Result<()> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let dm = own_group(write, id, user_id)?;
                if removed_id == user_id {
                    return Err(ErrorCode::OwnerCannotKickSelf.into());
                }
                if !dm.is_member(removed_id) {
                    return Err(ErrorCode::TargetNotDmMember.into());
                }

                app.take_out(write, &dm, user_id, removed_id, Removal::Kick)
            })
            .await
    }

    /// Makes somebody else in the group its owner.
    ///
    /// # Errors
    ///
    /// Refuses with `dm_owner_only`, `already_owner`, `user_not_found` or
    /// `target_not_dm_member`, and like [`App::leave_group`].
    pub async fn transfer_group(
        &self,
        user_id: UserId,
        id: ConversationId,
        new_owner_id: UserId,
    ) -> Result<()> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let dm = own_group(write, id, user_id)?;
                if new_owner_id == user_id {
                    return Err(ErrorCode::AlreadyOwner.into());
                }
                live_account(write, new_owner_id)?.ok_or(ErrorCode::UserNotFound)?;
                if !dm.is_member(new_owner_id) {
                    return Err(ErrorCode::TargetNotDmMember.into());
                }

                let members: Vec<_> = dm.member_ids().collect();
                app.set_owner(write, id, user_id, new_owner_id, &members)?;
                app.facts.refresh_dm(write, id)
            })
            .await
    }

    /// Takes somebody out of a group. The last thing they hear of it is that they are
    /// out: everything after goes to `remaining`, who are read here and not looked up
    /// later.
    fn take_out(
        &self,
        write: &mut Write<'_>,
        dm: &Dm,
        author: UserId,
        removed_id: UserId,
        reason: Removal,
    ) -> Result<()> {
        let id = dm.id;
        let members: Vec<_> = dm.member_ids().collect();
        let remaining: Vec<_> = dm.member_ids().filter(|user| *user != removed_id).collect();

        let event = SystemEvent::MemberRemoved {
            target_user_id: removed_id,
            target_display_name: name_of(write, removed_id)?,
            reason,
        };
        self.note(write, id, author, &event, &members)?;
        write.execute(
            "DELETE FROM dm_members WHERE dm_channel_id = ?1 AND user_id = ?2",
            (id, removed_id),
        )?;
        write.execute(
            "DELETE FROM read_states WHERE conversation_id = ?1 AND user_id = ?2",
            (id, removed_id),
        )?;

        match remaining.first() {
            Some(next) if dm.owner_id == Some(removed_id) => {
                self.set_owner(write, id, author, *next, &remaining)?;
            }
            Some(_) => {}
            None => {
                write.execute(
                    "UPDATE dm_channels SET deleted_at = ?2 WHERE id = ?1",
                    (id, clock::now()),
                )?;
            }
        }
        self.facts.refresh_dm(write, id)?;

        let event = ServerEvent::DmMemberRemoved {
            dm_channel_id: id,
            user_id: removed_id,
        };
        self.announce(write, Audience::Users(remaining), event);
        let event = ServerEvent::DmChannelClosed { dm_channel_id: id };
        self.announce(write, Audience::User(removed_id), event);

        let app = self.clone();
        write.after_commit(move || app.leave_call_of(id, removed_id));
        Ok(())
    }

    fn set_owner(
        &self,
        write: &mut Write<'_>,
        id: ConversationId,
        author: UserId,
        new_owner_id: UserId,
        readers: &[UserId],
    ) -> Result<()> {
        write.execute(
            "UPDATE dm_channels SET owner_id = ?2 WHERE id = ?1",
            (id, new_owner_id),
        )?;

        self.announce(
            write,
            Audience::Users(readers.to_vec()),
            ServerEvent::DmOwnerUpdated {
                dm_channel_id: id,
                new_owner_id,
            },
        );
        let event = SystemEvent::OwnerChanged {
            new_owner_id,
            new_owner_display_name: name_of(write, new_owner_id)?,
        };
        self.note(write, id, author, &event, readers)
    }
}

/// The name an account shows now.
fn name_of(write: &Write<'_>, user_id: UserId) -> Result<String> {
    let account = ProfileRow::load(write, user_id)?.ok_or(ErrorCode::UserNotFound)?;
    Ok(account.shown_name().to_owned())
}
