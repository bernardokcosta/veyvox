//! What somebody wants to be told about a space or a channel.

use serde::Deserialize;
use veyvox_domain::{
    ids::{ConversationId, SpaceId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::{ErrorCode, NotificationLevel, NotificationSetting, Patch, ServerEvent};
use veyvox_store::rusqlite::{self, Connection, OptionalExtension, Row, params};

use crate::{App, Failure, Result, clock, hub::Audience};

const HOUR_MS: i64 = 60 * 60 * 1000;

/// `PATCH` of the settings of a space or a channel.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EditNotifications {
    /// About what. `null` leaves it to the space, or to the default.
    pub level: Patch<NotificationLevel>,
    /// For how long nothing at all. `null` ends that.
    pub mute: Patch<MuteFor>,
    /// Only for a space.
    pub suppress_everyone: Option<bool>,
    /// Only for a space.
    pub suppress_roles: Option<bool>,
}

/// How long something stays silent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub enum MuteFor {
    #[serde(rename = "1h")]
    Hour,
    #[serde(rename = "8h")]
    EightHours,
    #[serde(rename = "24h")]
    Day,
    #[serde(rename = "indefinite")]
    Ever,
}

impl MuteFor {
    const fn ends_at(self, now: i64) -> Option<i64> {
        match self {
            Self::Hour => Some(now + HOUR_MS),
            Self::EightHours => Some(now + 8 * HOUR_MS),
            Self::Day => Some(now + 24 * HOUR_MS),
            Self::Ever => None,
        }
    }
}

impl App {
    /// What somebody set for the spaces they are in and the channels they see.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be read.
    pub async fn notification_settings(&self, user_id: UserId) -> Result<Vec<NotificationSetting>> {
        let app = self.clone();
        self.store
            .read(move |connection| {
                let settings = connection
                    .prepare_cached(&format!(
                        "SELECT {COLUMNS} FROM notification_settings WHERE user_id = ?1 \
                         ORDER BY space_id, channel_id"
                    ))?
                    .query_map([user_id], read)?
                    .collect::<Result<Vec<_>, _>>()?;

                Ok(settings
                    .into_iter()
                    .filter(|setting| app.is_reachable(user_id, setting))
                    .collect())
            })
            .await
    }

    fn is_reachable(&self, user_id: UserId, setting: &NotificationSetting) -> bool {
        self.space_for(user_id, setting.space_id)
            .is_ok_and(|space| {
                setting
                    .channel_id
                    .is_none_or(|id| space.can_view(id, user_id, self.facts.is_admin(user_id)))
            })
    }

    /// Changes what somebody is told about a space.
    ///
    /// # Errors
    ///
    /// Refuses a change of nothing, and who is not in the space.
    pub async fn edit_space_notifications(
        &self,
        user_id: UserId,
        space_id: SpaceId,
        change: EditNotifications,
    ) -> Result<NotificationSetting> {
        if change == EditNotifications::default() {
            return Err(ErrorCode::ValidationFailed.into());
        }
        self.space_for(user_id, space_id)?;

        self.store_notifications(user_id, space_id, None, change)
            .await
    }

    /// Changes what somebody is told about a channel. Which mentions count is for the
    /// whole space.
    ///
    /// # Errors
    ///
    /// Refuses a change of nothing or of which mentions count, and who does not see the
    /// channel.
    pub async fn edit_channel_notifications(
        &self,
        user_id: UserId,
        id: ConversationId,
        change: EditNotifications,
    ) -> Result<NotificationSetting> {
        let is_for_space = change.suppress_everyone.is_some() || change.suppress_roles.is_some();
        if is_for_space || change == EditNotifications::default() {
            return Err(ErrorCode::ValidationFailed.into());
        }
        let space = self.facts.space_of(id).ok_or(ErrorCode::ChannelNotFound)?;
        self.space_for(user_id, space.id)?;
        self.channel_with(user_id, id, Permissions::VIEW_CHANNEL)?;

        self.store_notifications(user_id, space.id, Some(id), change)
            .await
    }

    async fn store_notifications(
        &self,
        user_id: UserId,
        space_id: SpaceId,
        channel_id: Option<ConversationId>,
        change: EditNotifications,
    ) -> Result<NotificationSetting> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let stored = load(write, user_id, space_id, channel_id)?
                    .unwrap_or_else(|| nothing(space_id, channel_id));
                let setting = change.apply_to(&stored, clock::now());

                write.execute(
                    "DELETE FROM notification_settings \
                     WHERE user_id = ?1 AND space_id = ?2 AND channel_id IS ?3",
                    (user_id, space_id, channel_id),
                )?;
                if !says_nothing(&setting) {
                    write.execute(
                        "INSERT INTO notification_settings (user_id, space_id, channel_id, level, muted, muted_until, \
                         suppress_everyone, suppress_roles, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                        params![
                            user_id,
                            space_id,
                            channel_id,
                            setting.level.map(stored_level),
                            setting.muted,
                            setting.muted_until,
                            setting.suppress_everyone.unwrap_or_default(),
                            setting.suppress_roles.unwrap_or_default(),
                            setting.updated_at,
                        ],
                    )?;
                }

                let event = ServerEvent::NotificationSettingsUpdated {
                    setting: setting.clone(),
                };
                app.announce(write, Audience::User(user_id), event);
                Ok::<_, Failure>(setting)
            })
            .await
    }
}

/// What somebody is told about a channel, with what they chose for its space.
///
/// The level of the channel comes before the one of the space, and either can be
/// silent. The clients decide the same way (`resolveChannelNotificationPolicy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Alerts {
    pub level: NotificationLevel,
    pub is_muted: bool,
    pub suppresses_everyone: bool,
    pub suppresses_roles: bool,
}

impl Alerts {
    pub(crate) fn load(
        connection: &Connection,
        user_id: UserId,
        space_id: SpaceId,
        channel_id: ConversationId,
        now: i64,
    ) -> Result<Self> {
        let space = load(connection, user_id, space_id, None)?;
        let channel = load(connection, user_id, space_id, Some(channel_id))?;
        Ok(Self::of(space.as_ref(), channel.as_ref(), now))
    }

    fn of(
        space: Option<&NotificationSetting>,
        channel: Option<&NotificationSetting>,
        now: i64,
    ) -> Self {
        let level = |setting: Option<&NotificationSetting>| setting?.level;
        let is_muted = |setting: &NotificationSetting| {
            setting.muted && setting.muted_until.is_none_or(|until| until > now)
        };

        Self {
            level: level(channel)
                .or(level(space))
                .unwrap_or(NotificationLevel::Mentions),
            is_muted: space.is_some_and(is_muted) || channel.is_some_and(is_muted),
            suppresses_everyone: space.is_some_and(|space| space.suppress_everyone == Some(true)),
            suppresses_roles: space.is_some_and(|space| space.suppress_roles == Some(true)),
        }
    }
}

impl EditNotifications {
    /// The setting after the change. A silence that is over does not come back.
    fn apply_to(self, stored: &NotificationSetting, now: i64) -> NotificationSetting {
        let is_over = stored.muted_until.is_some_and(|until| until <= now);
        let (muted, muted_until) = match self.mute {
            Patch::Keep if stored.muted && !is_over => (true, stored.muted_until),
            Patch::Keep | Patch::Clear => (false, None),
            Patch::Set(duration) => (true, duration.ends_at(now)),
        };

        NotificationSetting {
            space_id: stored.space_id,
            channel_id: stored.channel_id,
            level: self.level.apply(stored.level),
            muted,
            muted_until,
            suppress_everyone: self.suppress_everyone.or(stored.suppress_everyone),
            suppress_roles: self.suppress_roles.or(stored.suppress_roles),
            // Always later than before, so that clients know which of two is newer.
            updated_at: now.max(stored.updated_at + 1),
        }
    }
}

const COLUMNS: &str = "space_id, channel_id, level, muted, muted_until, suppress_everyone, suppress_roles, updated_at";

fn read(row: &Row<'_>) -> rusqlite::Result<NotificationSetting> {
    let channel_id: Option<ConversationId> = row.get(1)?;
    let muted = row.get(3)?;
    let is_space = channel_id.is_none();

    Ok(NotificationSetting {
        space_id: row.get(0)?,
        channel_id,
        level: row.get::<_, Option<String>>(2)?.as_deref().and_then(level),
        muted,
        muted_until: if muted { row.get(4)? } else { None },
        suppress_everyone: is_space.then(|| row.get(5)).transpose()?,
        suppress_roles: is_space.then(|| row.get(6)).transpose()?,
        updated_at: row.get(7)?,
    })
}

fn load(
    connection: &Connection,
    user_id: UserId,
    space_id: SpaceId,
    channel_id: Option<ConversationId>,
) -> Result<Option<NotificationSetting>> {
    let setting = connection
        .prepare_cached(&format!(
            "SELECT {COLUMNS} FROM notification_settings \
             WHERE user_id = ?1 AND space_id = ?2 AND channel_id IS ?3"
        ))?
        .query_row((user_id, space_id, channel_id), read)
        .optional()?;
    Ok(setting)
}

/// What somebody has who chose nothing.
fn nothing(space_id: SpaceId, channel_id: Option<ConversationId>) -> NotificationSetting {
    let suppressed = channel_id.is_none().then_some(false);
    NotificationSetting {
        space_id,
        channel_id,
        level: None,
        muted: false,
        muted_until: None,
        suppress_everyone: suppressed,
        suppress_roles: suppressed,
        updated_at: 0,
    }
}

fn says_nothing(setting: &NotificationSetting) -> bool {
    setting.level.is_none()
        && !setting.muted
        && setting.suppress_everyone != Some(true)
        && setting.suppress_roles != Some(true)
}

const fn stored_level(level: NotificationLevel) -> &'static str {
    match level {
        NotificationLevel::All => "all",
        NotificationLevel::Mentions => "mentions",
        NotificationLevel::Nothing => "nothing",
    }
}

fn level(stored: &str) -> Option<NotificationLevel> {
    match stored {
        "all" => Some(NotificationLevel::All),
        "mentions" => Some(NotificationLevel::Mentions),
        "nothing" => Some(NotificationLevel::Nothing),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_000_000;

    fn muted(until: Option<i64>) -> NotificationSetting {
        NotificationSetting {
            muted: true,
            muted_until: until,
            ..nothing(SpaceId::new(1), None)
        }
    }

    #[test]
    fn a_silence_that_is_over_does_not_come_back() {
        let change = EditNotifications {
            level: Patch::Set(NotificationLevel::All),
            ..EditNotifications::default()
        };

        assert!(!change.apply_to(&muted(Some(NOW)), NOW).muted);
        assert_eq!(
            change.apply_to(&muted(Some(NOW + 1)), NOW).muted_until,
            Some(NOW + 1)
        );
        assert!(change.apply_to(&muted(None), NOW).muted);
    }

    #[test]
    fn a_change_is_always_later_than_the_one_before() {
        let stored = NotificationSetting {
            updated_at: NOW + 5,
            ..muted(None)
        };

        let setting = EditNotifications::default().apply_to(&stored, NOW);

        assert_eq!(setting.updated_at, NOW + 6);
    }
}
