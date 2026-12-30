//! What a space is called, looks like and lets in, and whose it is.

use serde::Deserialize;
use serde_json::Value;
use veyvox_domain::{
    ids::{ConversationId, SpaceId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::{
    ChannelKind, ErrorCode, ServerEvent, Space, Visibility,
    spaces::{AFK_TIMEOUTS, ChangeOwnerDisplay, ChangeSpace, TransferSpace},
};
use veyvox_store::{
    Write,
    rusqlite::{ToSql, types::Value as SqlValue},
};

use super::{
    access::existing,
    create::stored,
    names::{avatar_color, description, owner_title, space_name},
    view::load_space,
};
use crate::{
    App, Failure, Result, accounts::settings::is_color, facts, files::Picture, hub::Audience,
};

/// New values by column of `spaces`.
type Columns = Vec<(&'static str, SqlValue)>;

const fn is_of_the_owner(change: &ChangeSpace) -> bool {
    change.owner_title.is_change() || change.owner_display.is_some()
}

const fn has_pictures(change: &ChangeSpace) -> bool {
    change.icon.is_change() || change.banner.is_change()
}

/// The new values of everything that can be checked by itchange.
fn columns(change: &ChangeSpace) -> Result<Columns> {
    let mut columns = Columns::new();

    if let Some(title) = change.owner_title.clone().change() {
        columns.push(("owner_title", owner_title(title.as_deref())?.into()));
    }
    if let Some(display) = &change.owner_display {
        columns.extend(owner_display(display).ok_or(ErrorCode::SpaceOwnerDisplayInvalid)?);
    }
    if let Some(name) = &change.name {
        columns.push(("name", space_name(name)?.into()));
    }
    if let Some(color) = avatar_color(change.avatar_color.clone())?.change() {
        columns.push(("avatar_color", color.into()));
    }
    if let Some(visibility) = &change.visibility {
        let visibility = parse_visibility(visibility).ok_or(ErrorCode::SpaceVisibilityInvalid)?;
        columns.push(("visibility", stored(visibility).to_owned().into()));
    }
    if let Some(text) = change.description.clone().change() {
        columns.push(("description", text.as_deref().and_then(description).into()));
    }
    if let Some(seconds) = change.afk_timeout_seconds {
        if !AFK_TIMEOUTS.contains(&seconds) {
            return Err(ErrorCode::SpaceAfkInvalidTimeout.into());
        }
        columns.push(("afk_timeout_seconds", seconds.into()));
    }
    Ok(columns)
}

impl App {
    /// Changes a space, all of what was asked or nothing, and shows it to its members.
    ///
    /// # Errors
    ///
    /// Refuses without `MANAGE_SPACE`, how the owner appears to anybody else, and every
    /// value that is not all right.
    pub async fn change_space(
        &self,
        user_id: UserId,
        space_id: SpaceId,
        change: ChangeSpace,
    ) -> Result<Space> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let space = existing(write, space_id)?;
                if is_of_the_owner(&change) && space.owner_id != user_id {
                    return Err(ErrorCode::SpaceOwnerOnly.into());
                }
                app.need(&space, user_id, Permissions::MANAGE_SPACE)?;

                let mut columns = columns(&change)?;
                if let Some(channel) = change.afk_channel_id.clone().change() {
                    let channel = channel.map(|id| voice_channel(&space, &id)).transpose()?;
                    columns.push((
                        "afk_channel_id",
                        channel.map(|id| id.get().cast_signed()).into(),
                    ));
                }
                if columns.is_empty() && !has_pictures(&change) {
                    return Err(ErrorCode::NoFieldsToUpdate.into());
                }

                app.change_pictures(write, user_id, space_id, &change)?;
                for (column, value) in &columns {
                    set(write, space_id, column, value)?;
                }
                let is_afk_change = change.afk_channel_id.is_change();
                if is_afk_change {
                    app.facts.refresh_space(write, space_id)?;
                }

                // The setting before what follows from it: clients look at it then.
                let space = app.announce_space(write, space_id)?;
                if is_afk_change {
                    app.check_voice(write, space_id);
                }
                Ok::<_, Failure>(space)
            })
            .await
    }

    /// Gives a space to another member. How the owner appeared was a choice of the one
    /// before, so it does not go along.
    ///
    /// # Errors
    ///
    /// Refuses anybody but the owner, and somebody who is not a member.
    pub async fn transfer_space(
        &self,
        user_id: UserId,
        space_id: SpaceId,
        request: TransferSpace,
    ) -> Result<Space> {
        let new_owner = request
            .new_owner_id
            .filter(|id| !id.is_empty())
            .ok_or(ErrorCode::NewOwnerRequired)?;

        let app = self.clone();
        self.store
            .write(move |write| {
                let space = existing(write, space_id)?;
                if space.owner_id != user_id {
                    return Err(ErrorCode::SpaceOwnerOnly.into());
                }
                let new_owner: UserId = new_owner
                    .parse()
                    .map_err(|_| ErrorCode::NewOwnerNotMember)?;
                if new_owner == user_id {
                    return Err(ErrorCode::AlreadyOwner.into());
                }
                if !space.members.contains_key(&new_owner) {
                    return Err(ErrorCode::NewOwnerNotMember.into());
                }

                write.execute(
                    "UPDATE spaces SET owner_id = ?2, owner_title = NULL, owner_color = NULL, owner_color_override = 0, \
                     owner_hoisted = 1, owner_crown = 0, owner_mentionable = 0 WHERE id = ?1",
                    (space_id, new_owner),
                )?;
                app.facts.refresh_space(write, space_id)?;
                let space = app.announce_space(write, space_id)?;
                app.announce_access(write, space_id);
                Ok::<_, Failure>(space)
            })
            .await
    }

    fn announce_space(&self, write: &mut Write<'_>, space_id: SpaceId) -> Result<Space> {
        let space = load_space(write, space_id)?.ok_or(ErrorCode::SpaceNotFound)?;
        let event = ServerEvent::SpaceUpdated {
            space: space.clone(),
        };
        self.announce(write, Audience::Space(space_id), event);
        Ok(space)
    }

    /// Stores new pictures and deletes the files of those before.
    pub(super) fn change_pictures(
        &self,
        write: &mut Write<'_>,
        user_id: UserId,
        space_id: SpaceId,
        change: &ChangeSpace,
    ) -> Result<()> {
        let old = load_space(write, space_id)?.ok_or(ErrorCode::SpaceNotFound)?;
        let pictures = [
            (
                &change.icon,
                old.icon,
                "icon",
                Picture::Avatar,
                ErrorCode::IconUrlInvalid,
            ),
            (
                &change.banner,
                old.banner,
                "banner",
                Picture::Banner,
                ErrorCode::BannerUrlInvalid,
            ),
        ];

        let mut replaced = Vec::new();
        for (sent, old, column, kind, invalid) in pictures {
            let Some(sent) = sent.clone().change() else {
                continue;
            };
            let new = self.claim_picture(
                write,
                user_id,
                kind,
                sent.as_deref(),
                old.as_deref(),
                invalid,
            )?;
            set(write, space_id, column, &new)?;
            replaced.extend(old.filter(|old| Some(old) != new.as_ref()));
        }
        self.discard_files(write, replaced)?;
        Ok(())
    }
}

fn set(write: &Write<'_>, space_id: SpaceId, column: &str, value: &dyn ToSql) -> Result<()> {
    write.execute(
        &format!("UPDATE spaces SET {column} = ?2 WHERE id = ?1"),
        (space_id, value),
    )?;
    Ok(())
}

fn voice_channel(space: &facts::Space, sent: &str) -> Result<ConversationId> {
    sent.parse()
        .ok()
        .filter(|id| {
            space
                .channels
                .get(id)
                .is_some_and(|channel| channel.kind == ChannelKind::Voice)
        })
        .ok_or_else(|| ErrorCode::SpaceAfkInvalidChannel.into())
}

fn parse_visibility(text: &str) -> Option<Visibility> {
    match text {
        "public" => Some(Visibility::Public),
        "request" => Some(Visibility::Request),
        "private" => Some(Visibility::Private),
        _ => None,
    }
}

/// The columns of a change of how the owner appears, or `None` if it is not one.
fn owner_display(sent: &Value) -> Option<Columns> {
    let change = ChangeOwnerDisplay::deserialize(sent).ok()?;
    let mut columns = Columns::new();

    if let Some(color) = change.color.change() {
        let is_all_right = color.as_deref().is_none_or(is_color);
        let color = color.map(|color| color.to_ascii_lowercase());
        columns.push(("owner_color", is_all_right.then_some(color)?.into()));
    }
    for (column, value) in [
        ("owner_hoisted", change.hoisted),
        ("owner_color_override", change.color_overrides_roles),
        ("owner_crown", change.crown),
        ("owner_mentionable", change.mentionable),
    ] {
        columns.extend(value.map(|value| (column, value.into())));
    }
    (!columns.is_empty()).then_some(columns)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use serde_json::json;

    use super::*;

    #[test]
    fn a_change_of_the_owner_display_names_only_what_changes() {
        let columns = owner_display(&json!({ "crown": true, "color": "#A0B1C2" })).unwrap();

        assert_eq!(
            columns,
            [
                ("owner_color", SqlValue::from("#a0b1c2".to_owned())),
                ("owner_crown", SqlValue::from(true)),
            ]
        );
    }

    #[rstest]
    #[case::nothing(json!({}))]
    #[case::no_object(json!("crown"))]
    #[case::an_unknown_name(json!({ "crown": true, "hat": true }))]
    #[case::no_flag(json!({ "crown": 1 }))]
    #[case::no_color(json!({ "color": "red" }))]
    fn anything_else_is_no_owner_display(#[case] sent: Value) {
        assert_eq!(owner_display(&sent), None);
    }
}
