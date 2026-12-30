//! What somebody changes about their own account.

pub(crate) use veyvox_domain::accounts::is_color;
use veyvox_domain::{
    accounts::{AVATAR_COLORS, BIO_MAX, CUSTOM_STATUS_MAX, DISPLAY_NAME_MAX},
    ids::UserId,
};
use veyvox_protocol::{ChangeAccount, ErrorCode, Patch, ServerEvent, User};
use veyvox_store::{Write, rusqlite::params};

use super::ProfileRow;
use crate::{App, Failure, Refusal, Result, clock, files::Picture, hub::Audience};

/// Whether it changes what others keep about the account, for which it has a time.
const fn is_profile(change: &ChangeAccount) -> bool {
    change.display_name.is_change()
        || change.avatar.is_change()
        || change.banner.is_change()
        || change.accent_color.is_change()
        || change.avatar_color.is_change()
        || change.bio.is_change()
}

/// Whether others see what it changes.
const fn is_shown(change: &ChangeAccount) -> bool {
    is_profile(change) || change.custom_status.is_change()
}

const fn is_empty(change: &ChangeAccount) -> bool {
    !is_shown(change)
        && change.status.is_none()
        && change.discoverable.is_none()
        && change.show_activity.is_none()
        && change.direct_connections.is_none()
        && change.error_reports.is_none()
        && change.developer_mode.is_none()
}

/// Trims every text and refuses those that are not all right. An empty one is none.
fn check(change: ChangeAccount) -> Result<ChangeAccount> {
    let accent_color = trim(change.accent_color);
    if let Patch::Set(color) = &accent_color
        && !is_color(color)
    {
        return Err(ErrorCode::AccentColorInvalid.into());
    }
    let avatar_color = trim(change.avatar_color);
    if let Patch::Set(color) = &avatar_color
        && !AVATAR_COLORS.contains(&color.as_str())
    {
        return Err(ErrorCode::AvatarColorInvalid.into());
    }

    Ok(ChangeAccount {
        display_name: limited(
            change.display_name,
            DISPLAY_NAME_MAX,
            ErrorCode::DisplayNameTooLong,
        )?,
        bio: limited(change.bio, BIO_MAX, ErrorCode::BioTooLong)?,
        custom_status: limited(
            change.custom_status,
            CUSTOM_STATUS_MAX,
            ErrorCode::CustomStatusTooLong,
        )?,
        accent_color,
        avatar_color,
        ..change
    })
}

/// The trimmed text, or none if nothing is left.
pub(crate) fn trim(text: Patch<String>) -> Patch<String> {
    match text {
        Patch::Set(text) if text.trim().is_empty() => Patch::Clear,
        Patch::Set(text) => Patch::Set(text.trim().to_owned()),
        other => other,
    }
}

/// The trimmed text, refused with `too_long` if it is longer than `max`.
pub(crate) fn limited(
    text: Patch<String>,
    max: usize,
    too_long: ErrorCode,
) -> Result<Patch<String>> {
    let text = trim(text);
    if let Patch::Set(text) = &text
        && text.encode_utf16().count() > max
    {
        return Err(Refusal::new(too_long).with("max", max).into());
    }
    Ok(text)
}

impl App {
    /// Somebody's own account.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be read.
    pub async fn own_account(&self, user_id: UserId) -> Result<User> {
        let app = self.clone();
        self.store
            .read(move |connection| {
                let profile =
                    ProfileRow::load(connection, user_id)?.ok_or(ErrorCode::AccountDeleted)?;
                Ok(profile.own_view(&app.presence))
            })
            .await
    }

    /// An account as others see it.
    ///
    /// # Errors
    ///
    /// Refuses with `user_not_found`.
    pub async fn view_account(&self, user_id: UserId) -> Result<User> {
        let app = self.clone();
        self.store
            .read(move |connection| {
                let profile =
                    ProfileRow::load(connection, user_id)?.ok_or(ErrorCode::UserNotFound)?;
                Ok(profile.view(&app.presence))
            })
            .await
    }

    /// Changes somebody's profile and settings, and shows it to whoever knows them.
    ///
    /// # Errors
    ///
    /// Refuses with `no_fields_to_update`, the profile of a bot with
    /// `bot_profile_owner_only`, and every value that is not all right.
    pub async fn change_account(&self, user_id: UserId, change: ChangeAccount) -> Result<User> {
        let is_bot = self
            .facts
            .account(user_id)
            .is_some_and(|account| account.is_bot);
        if is_bot && is_profile(&change) {
            return Err(ErrorCode::BotProfileOwnerOnly.into());
        }
        if is_empty(&change) {
            return Err(ErrorCode::NoFieldsToUpdate.into());
        }

        let change = check(change)?;
        if let Some(status) = change.status {
            self.choose_status(user_id, status).await?;
        }
        let hides_activity = change.show_activity == Some(false);

        let app = self.clone();
        let user = self
            .store
            .write(move |write| {
                app.store_account(write, user_id, &change)?;
                let profile = ProfileRow::load(write, user_id)?.ok_or(ErrorCode::UserNotFound)?;
                let own = profile.clone().own_view(&app.presence);

                if is_shown(&change) {
                    let others = app.facts.acquaintances(user_id).into_iter().collect();
                    let user = profile.view(&app.presence);
                    app.announce(
                        write,
                        Audience::Users(others),
                        ServerEvent::UserUpdated { user },
                    );
                }
                app.announce(
                    write,
                    Audience::User(user_id),
                    ServerEvent::UserUpdated { user: own.clone() },
                );
                Ok::<_, Failure>(own)
            })
            .await?;

        if hides_activity {
            self.set_activities(user_id, Vec::new());
        }
        Ok(user)
    }

    fn store_account(
        &self,
        write: &mut Write<'_>,
        user_id: UserId,
        change: &ChangeAccount,
    ) -> Result<()> {
        let (avatar, banner): (Option<String>, Option<String>) = write.query_row(
            "SELECT avatar, banner FROM users WHERE id = ?1 AND is_deleted = 0",
            [user_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;

        let mut replaced = Vec::new();
        let pictures = [
            (
                &change.avatar,
                avatar,
                "avatar",
                Picture::Avatar,
                ErrorCode::AvatarUrlInvalid,
            ),
            (
                &change.banner,
                banner,
                "banner",
                Picture::Banner,
                ErrorCode::BannerUrlInvalid,
            ),
        ];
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
            write.execute(
                &format!("UPDATE users SET {column} = ?2 WHERE id = ?1"),
                (user_id, &new),
            )?;
            replaced.extend(old.filter(|old| Some(old) != new.as_ref()));
        }
        self.discard_files(write, replaced)?;

        for (column, value) in [
            ("display_name", &change.display_name),
            ("accent_color", &change.accent_color),
            ("avatar_color", &change.avatar_color),
            ("bio", &change.bio),
            ("custom_status", &change.custom_status),
        ] {
            if let Some(value) = value.clone().change() {
                write.execute(
                    &format!("UPDATE users SET {column} = ?2 WHERE id = ?1"),
                    (user_id, value),
                )?;
            }
        }
        write.execute(
            "UPDATE users SET discoverable = coalesce(?2, discoverable), show_activity = coalesce(?3, show_activity), \
             developer_mode = coalesce(?4, developer_mode), profile_updated_at = coalesce(?5, profile_updated_at), \
             direct_connections = coalesce(?6, direct_connections), error_reports = coalesce(?7, error_reports) \
             WHERE id = ?1",
            params![
                user_id,
                change.discoverable,
                change.show_activity,
                change.developer_mode,
                is_profile(change).then(clock::now),
                change.direct_connections,
                change.error_reports
            ],
        )?;
        self.facts.refresh_account(write, user_id)
    }
}
