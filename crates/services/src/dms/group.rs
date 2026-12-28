//! Making a group, and its name and picture.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use veyvox_domain::ids::{ConversationId, UserId};
use veyvox_protocol::{DmChannel, ErrorCode, Patch, ServerEvent};
use veyvox_store::{
    Write,
    rusqlite::{Connection, OptionalExtension, params},
};

use super::{MAX_MEMBERS, check_may_add, live_account, own_group, system::SystemEvent};
use crate::{
    App, Failure, Refusal, Result, clock,
    facts::Dm,
    files::{Picture, is_safe_name, name_of},
    hub::Audience,
};

/// How many people somebody starts a group with at least, themselves aside.
const MIN_OTHERS: usize = 2;
const NAME_MAX: usize = 50;
const ICON_MAX_MB: i64 = 8;

/// `POST /dm/group`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateGroup {
    /// Whom to start it with.
    #[serde(default)]
    pub users: Vec<Invited>,
    /// The conversation of two it grew out of. Whoever is in there can be added
    /// without being a friend.
    #[serde(default)]
    pub from_dm_channel_id: Option<ConversationId>,
}

/// One of the people to start a group with.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Invited {
    /// Which account.
    pub id: UserId,
}

/// `PATCH /dm/:id`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct ChangeGroup {
    pub name: Patch<String>,
    pub icon: Patch<String>,
}

/// What a group looks like.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct GroupLook {
    pub id: ConversationId,
    pub name: Option<String>,
    pub icon: Option<String>,
    pub metadata_updated_at: i64,
}

impl App {
    /// Starts a group with friends and own bots.
    ///
    /// # Errors
    ///
    /// Refuses too few or too many people, somebody named twice or not there, whoever
    /// asks among them, and `not_a_friend`.
    pub async fn create_group(&self, user_id: UserId, request: CreateGroup) -> Result<DmChannel> {
        let others = check_others(user_id, &request.users)?;

        let app = self.clone();
        self.store
            .write(move |write| {
                let exempt = match request.from_dm_channel_id {
                    Some(id) => people_of_pair(write, id, user_id)?,
                    None => Vec::new(),
                };
                let mut added = Vec::new();
                for other in others {
                    let account = live_account(write, other)?.ok_or(ErrorCode::UsersNotFound)?;
                    if !exempt.contains(&other) {
                        check_may_add(write, user_id, &account)?;
                    }
                    added.push(account);
                }

                let mut members = vec![user_id];
                members.extend(added.iter().map(super::ProfileRow::id));
                let id = app.insert_group(write, user_id, &members)?;
                app.facts.refresh_dm(write, id)?;

                let channel = app.view_dm(write, id)?;
                let event = ServerEvent::DmChannelCreated {
                    dm_channel: channel.clone(),
                };
                app.announce(write, Audience::Users(members.clone()), event);
                for account in &added {
                    let event = SystemEvent::MemberAdded {
                        target_user_id: account.id(),
                        target_display_name: account.shown_name().to_owned(),
                    };
                    app.note(write, id, user_id, &event, &members)?;
                }
                Ok::<_, Failure>(channel)
            })
            .await
    }

    fn insert_group(
        &self,
        write: &Write<'_>,
        owner_id: UserId,
        members: &[UserId],
    ) -> Result<ConversationId> {
        let id = self.ids.next(ConversationId::new);
        write.execute(
            "INSERT INTO conversations (id, kind) VALUES (?1, 'dm')",
            [id],
        )?;
        write.execute(
            "INSERT INTO dm_channels (id, owner_id, created_at) VALUES (?1, ?2, ?3)",
            (id, owner_id, clock::now()),
        )?;
        for member in members {
            write.execute(
                "INSERT INTO dm_members (dm_channel_id, user_id) VALUES (?1, ?2)",
                (id, member),
            )?;
        }
        Ok(id)
    }

    /// Changes the name or the picture of a group. Nothing happens if they are the
    /// same as before.
    ///
    /// # Errors
    ///
    /// Refuses anybody but its owner, a name that is too long, and a picture that is
    /// none or belongs to somebody else.
    pub async fn change_group(
        &self,
        user_id: UserId,
        id: ConversationId,
        request: ChangeGroup,
    ) -> Result<GroupLook> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let dm = own_group(write, id, user_id)?;
                let old = load_look(write, id)?;

                let name = match request.name.change() {
                    Some(name) => check_name(name)?,
                    None => old.name.clone(),
                };
                let icon = match request.icon.change() {
                    Some(icon) => app.claim_icon(write, user_id, icon.as_deref(), &old)?,
                    None => old.icon.clone(),
                };
                if name == old.name && icon == old.icon {
                    return Ok(old);
                }

                let new = GroupLook {
                    id,
                    name,
                    icon,
                    metadata_updated_at: clock::now(),
                };
                app.store_look(write, user_id, &dm, old, &new)?;
                Ok::<_, Failure>(new)
            })
            .await
    }

    fn claim_icon(
        &self,
        write: &mut Write<'_>,
        user_id: UserId,
        sent: Option<&str>,
        old: &GroupLook,
    ) -> Result<Option<String>> {
        let old = old.icon.as_deref();
        if let Some(name) = sent.map(name_of).filter(|name| is_safe_name(name))
            && old.map(name_of) != Some(name)
        {
            check_icon(write, user_id, name)?;
        }

        self.claim_picture(
            write,
            user_id,
            Picture::Avatar,
            sent,
            old,
            ErrorCode::IconUrlInvalid,
        )
    }

    /// Stores how a group looks now and tells everybody in it.
    fn store_look(
        &self,
        write: &mut Write<'_>,
        user_id: UserId,
        dm: &Dm,
        old: GroupLook,
        new: &GroupLook,
    ) -> Result<()> {
        write.execute(
            "UPDATE dm_channels SET name = ?2, icon = ?3, metadata_updated_at = ?4 WHERE id = ?1",
            params![new.id, new.name, new.icon, new.metadata_updated_at],
        )?;

        let members: Vec<_> = dm.member_ids().collect();
        let event = ServerEvent::DmChannelUpdated {
            dm_channel_id: new.id,
            name: new.name.clone(),
            icon: new.icon.clone(),
        };
        self.announce(write, Audience::Users(members.clone()), event);

        if new.name != old.name {
            let event = SystemEvent::NameChanged {
                old_name: old.name,
                new_name: new.name.clone(),
            };
            self.note(write, new.id, user_id, &event, &members)?;
        }
        if new.icon != old.icon {
            self.note(write, new.id, user_id, &SystemEvent::IconChanged, &members)?;
            self.discard_files(write, old.icon)?;
        }
        Ok(())
    }
}

/// Whom somebody wants in a group, if they can be in one together.
fn check_others(user_id: UserId, invited: &[Invited]) -> Result<BTreeSet<UserId>> {
    if invited.len() < MIN_OTHERS {
        return Err(Refusal::new(ErrorCode::GroupDmTooFewMembers)
            .with("min", MIN_OTHERS)
            .into());
    }
    let requested = invited.len() + 1;
    if requested > MAX_MEMBERS {
        return Err(Refusal::new(ErrorCode::GroupDmTooManyMembers)
            .with("max", MAX_MEMBERS)
            .with("requested", requested)
            .into());
    }

    let others: BTreeSet<_> = invited.iter().map(|invited| invited.id).collect();
    if others.len() != invited.len() {
        return Err(ErrorCode::DuplicateUsers.into());
    }
    if others.contains(&user_id) {
        return Err(ErrorCode::GroupDmIncludesSelf.into());
    }
    Ok(others)
}

/// Who is in a conversation of two, if `user_id` is one of them.
fn people_of_pair(
    connection: &Connection,
    id: ConversationId,
    user_id: UserId,
) -> Result<Vec<UserId>> {
    let dm = Dm::load(connection, id)?
        .filter(|dm| dm.owner_id.is_none() && !dm.is_deleted && dm.is_member(user_id));
    Ok(dm.map_or_default(|dm| dm.member_ids().collect()))
}

fn load_look(connection: &Connection, id: ConversationId) -> Result<GroupLook> {
    connection
        .prepare_cached("SELECT name, icon, metadata_updated_at FROM dm_channels WHERE id = ?1")?
        .query_row([id], |row| {
            Ok(GroupLook {
                id,
                name: row.get(0)?,
                icon: row.get(1)?,
                metadata_updated_at: row.get(2)?,
            })
        })
        .optional()?
        .ok_or_else(|| ErrorCode::DmNotFound.into())
}

/// The name as it is stored. An empty one is none.
fn check_name(name: Option<String>) -> Result<Option<String>> {
    let name = name
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty());

    if name
        .as_deref()
        .is_some_and(|name| name.encode_utf16().count() > NAME_MAX)
    {
        return Err(Refusal::new(ErrorCode::GroupDmNameLength)
            .with("min", 1)
            .with("max", NAME_MAX)
            .into());
    }
    Ok(name)
}

/// Says what is wrong with an uploaded file as a picture of a group.
fn check_icon(connection: &Connection, user_id: UserId, name: &str) -> Result<()> {
    let (uploader_id, is_sent, mimetype, size) = connection
        .prepare_cached(
            "SELECT uploader_id, message_id IS NOT NULL, mimetype, size FROM attachments WHERE filename = ?1",
        )?
        .query_row([name], |row| {
            Ok((
                row.get::<_, Option<UserId>>(0)?,
                row.get::<_, bool>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })
        .optional()?
        .ok_or(ErrorCode::AttachmentNotFound)?;

    if uploader_id != Some(user_id) {
        return Err(ErrorCode::AttachmentNotOwned.into());
    }
    if is_sent {
        return Err(ErrorCode::IconUrlInvalid.into());
    }
    if !mimetype.starts_with("image/") {
        return Err(ErrorCode::IconNotImage.into());
    }
    if size > ICON_MAX_MB * 1024 * 1024 {
        return Err(Refusal::new(ErrorCode::IconTooLarge)
            .with("max", ICON_MAX_MB)
            .into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn invited(ids: impl IntoIterator<Item = u64>) -> Vec<Invited> {
        ids.into_iter()
            .map(|id| Invited {
                id: UserId::new(id),
            })
            .collect()
    }

    #[rstest]
    #[case::one_other(invited([2]), ErrorCode::GroupDmTooFewMembers)]
    #[case::eleven_people(invited(2..=11), ErrorCode::GroupDmTooManyMembers)]
    #[case::somebody_twice(invited([2, 3, 2]), ErrorCode::DuplicateUsers)]
    #[case::oneself(invited([1, 2]), ErrorCode::GroupDmIncludesSelf)]
    fn a_group_is_of_three_to_ten_different_people(
        #[case] others: Vec<Invited>,
        #[case] code: ErrorCode,
    ) {
        let refused = check_others(UserId::new(1), &others).unwrap_err();

        assert!(matches!(refused, Failure::Refused(refusal) if refusal.code == code));
        assert!(check_others(UserId::new(1), &invited(2..=10)).is_ok());
    }

    #[rstest]
    #[case(None, None)]
    #[case(Some("  "), None)]
    #[case(Some(" Us "), Some("Us"))]
    fn a_name_is_trimmed_and_an_empty_one_is_none(
        #[case] sent: Option<&str>,
        #[case] stored: Option<&str>,
    ) {
        let name = check_name(sent.map(str::to_owned)).unwrap();

        assert_eq!(name.as_deref(), stored);
        assert!(check_name(Some("x".repeat(NAME_MAX))).is_ok());
        assert!(check_name(Some("x".repeat(NAME_MAX + 1))).is_err());
    }
}
