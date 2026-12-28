//! What admins decide about the instance as a whole.

use serde::{Deserialize, Serialize};
use veyvox_domain::ids::UserId;
use veyvox_protocol::{ErrorCode, Patch, ServerEvent};
use veyvox_store::rusqlite::{Connection, params};

use super::{CleanupSettings, numbers::whole};
use crate::{App, Failure, Refusal, Result, clock, hub::Audience};

const NAME_MAX: usize = 32;
const MEGABYTE: i64 = 1024 * 1024;
/// More than any disk has, and still a number JavaScript can count bytes with.
const MAX_MEGABYTES: i64 = 8_589_934_591;
/// What a key begins with when it is shown. The rest is its end.
const MASK: &str = "****";
const SHOWN_OF_KEY: usize = 4;

/// `GET /settings/instance`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
#[expect(clippy::struct_excessive_bools, reason = "independent settings")]
pub struct InstanceSettings {
    pub instance_name: String,
    pub registration_open: bool,
    pub space_creation_open: bool,
    /// The end of the key. All of it never leaves the server this way.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gif_api_key: Option<String>,
    pub gif_enabled: bool,
    /// The end of the key.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub giphy_api_key: Option<String>,
    pub giphy_enabled: bool,
    pub max_upload_size_mb: i64,
    pub max_sticker_size_mb: i64,
    #[serde(flatten)]
    pub disk_cleanup: CleanupSettings,
}

/// `PATCH /settings/instance`. What is left out stays.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct ChangeInstance {
    pub instance_name: Option<String>,
    pub registration_open: Option<bool>,
    pub space_creation_open: Option<bool>,
    /// An empty one takes the key away. One as it is shown changes nothing.
    pub gif_api_key: Patch<String>,
    /// The same.
    pub giphy_api_key: Patch<String>,
    pub max_upload_size_mb: Option<f64>,
    pub max_sticker_size_mb: Option<f64>,
    pub disk_cleanup_enabled: Option<bool>,
    pub disk_cleanup_threshold_percent: Option<f64>,
    pub disk_cleanup_target_percent: Option<f64>,
    pub disk_cleanup_min_age_days: Option<f64>,
}

/// The settings as they are stored.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Stored {
    name: String,
    /// `None` leaves it to the operator.
    registration_open: Option<bool>,
    space_creation_open: bool,
    gif_key: Option<String>,
    giphy_key: Option<String>,
    max_upload_bytes: Option<i64>,
    max_sticker_bytes: Option<i64>,
    cleanup: CleanupSettings,
}

impl App {
    /// The settings of the instance, for its admins.
    ///
    /// # Errors
    ///
    /// Refuses with `forbidden`.
    pub async fn instance_settings(&self, user_id: UserId) -> Result<InstanceSettings> {
        self.require_admin(user_id)?;
        let stored = self.store.read(Stored::load).await?;
        Ok(self.show(stored))
    }

    /// Changes them.
    ///
    /// # Errors
    ///
    /// Refuses with `forbidden`, or with what is wrong with a value.
    pub async fn change_instance(
        &self,
        user_id: UserId,
        change: ChangeInstance,
    ) -> Result<InstanceSettings> {
        self.require_admin(user_id)?;

        let app = self.clone();
        let stored = self
            .store
            .write(move |write| {
                let old = Stored::load(write)?;
                let new = old.clone().changed(change)?;
                new.save(write)?;

                if new.space_creation_open != old.space_creation_open {
                    let event = ServerEvent::InstanceSettingsUpdated {
                        space_creation_open: new.space_creation_open,
                    };
                    app.announce(write, Audience::All, event);
                }
                Ok::<_, Failure>(new)
            })
            .await?;
        Ok(self.show(stored))
    }

    fn show(&self, stored: Stored) -> InstanceSettings {
        InstanceSettings {
            registration_open: stored
                .registration_open
                .unwrap_or(self.settings.registration_open),
            space_creation_open: stored.space_creation_open,
            gif_enabled: stored.gif_key.is_some(),
            gif_api_key: stored.gif_key.as_deref().map(masked),
            giphy_enabled: stored.giphy_key.is_some(),
            giphy_api_key: stored.giphy_key.as_deref().map(masked),
            max_upload_size_mb: megabytes(stored.max_upload_bytes, self.settings.max_upload_size),
            max_sticker_size_mb: megabytes(
                stored.max_sticker_bytes,
                self.settings.max_sticker_size,
            ),
            disk_cleanup: stored.cleanup,
            instance_name: stored.name,
        }
    }
}

impl Stored {
    fn load(connection: &Connection) -> Result<Self> {
        let cleanup = CleanupSettings::load(connection)?;
        let stored = connection.query_row(
            "SELECT instance_name, registration_open, space_creation_open, gif_api_key, giphy_api_key, \
                    max_upload_size_bytes, max_sticker_size_bytes FROM instance_settings",
            [],
            |row| {
                Ok(Self {
                    name: row.get(0)?,
                    registration_open: row.get(1)?,
                    space_creation_open: row.get(2)?,
                    gif_key: row.get(3)?,
                    giphy_key: row.get(4)?,
                    max_upload_bytes: row.get(5)?,
                    max_sticker_bytes: row.get(6)?,
                    cleanup,
                })
            },
        )?;
        Ok(stored)
    }

    fn save(&self, connection: &Connection) -> Result<()> {
        connection.execute(
            "UPDATE instance_settings SET instance_name = ?1, registration_open = ?2, space_creation_open = ?3, \
             gif_api_key = ?4, giphy_api_key = ?5, max_upload_size_bytes = ?6, max_sticker_size_bytes = ?7, \
             updated_at = ?8",
            params![
                self.name,
                self.registration_open,
                self.space_creation_open,
                self.gif_key,
                self.giphy_key,
                self.max_upload_bytes,
                self.max_sticker_bytes,
                clock::now(),
            ],
        )?;
        self.cleanup.save(connection)
    }

    fn changed(self, change: ChangeInstance) -> Result<Self, Refusal> {
        let cleanup = self.cleanup.changed(&change)?;

        Ok(Self {
            name: match change.instance_name {
                Some(name) => checked_name(&name)?,
                None => self.name,
            },
            registration_open: change.registration_open.or(self.registration_open),
            space_creation_open: change
                .space_creation_open
                .unwrap_or(self.space_creation_open),
            gif_key: changed_key(change.gif_api_key, self.gif_key),
            giphy_key: changed_key(change.giphy_api_key, self.giphy_key),
            max_upload_bytes: changed_size(
                change.max_upload_size_mb,
                self.max_upload_bytes,
                ErrorCode::UploadLimitOutOfRange,
            )?,
            max_sticker_bytes: changed_size(
                change.max_sticker_size_mb,
                self.max_sticker_bytes,
                ErrorCode::StickerLimitOutOfRange,
            )?,
            cleanup,
        })
    }
}

fn checked_name(name: &str) -> Result<String, Refusal> {
    let name = name.trim();
    if (1..=NAME_MAX).contains(&name.encode_utf16().count()) {
        Ok(name.to_owned())
    } else {
        Err(Refusal::new(ErrorCode::InstanceNameLength)
            .with("min", 1)
            .with("max", NAME_MAX))
    }
}

fn changed_key(change: Patch<String>, old: Option<String>) -> Option<String> {
    match change {
        Patch::Keep => old,
        Patch::Set(shown) if shown.starts_with(MASK) => old,
        Patch::Set(key) => Some(key.trim().to_owned()).filter(|key| !key.is_empty()),
        Patch::Clear => None,
    }
}

fn changed_size(
    change: Option<f64>,
    old: Option<i64>,
    code: ErrorCode,
) -> Result<Option<i64>, Refusal> {
    match change {
        Some(size) => Ok(Some(whole(size, 1..=MAX_MEGABYTES, code)? * MEGABYTE)),
        None => Ok(old),
    }
}

/// The end of a key, which is enough to tell two apart.
fn masked(key: &str) -> String {
    let start = key
        .char_indices()
        .rev()
        .nth(SHOWN_OF_KEY - 1)
        .map_or(0, |(at, _)| at);
    format!("{MASK}{}", key.get(start..).unwrap_or_default())
}

/// A size an admin chose or, without one, the operator, rounded to megabytes.
pub(super) fn megabytes(chosen: Option<i64>, default: u64) -> i64 {
    let bytes = chosen.unwrap_or_else(|| i64::try_from(default).unwrap_or(i64::MAX));
    bytes.saturating_add(MEGABYTE / 2) / MEGABYTE
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::kept(Patch::Keep, Some("old"))]
    #[case::as_shown(Patch::Set("****1234".to_owned()), Some("old"))]
    #[case::new(Patch::Set(" new ".to_owned()), Some("new"))]
    #[case::emptied(Patch::Set(String::new()), None)]
    #[case::cleared(Patch::Clear, None)]
    fn a_key_changes_only_when_another_one_was_typed(
        #[case] change: Patch<String>,
        #[case] expected: Option<&str>,
    ) {
        assert_eq!(
            changed_key(change, Some("old".to_owned())).as_deref(),
            expected
        );
    }

    #[test]
    fn a_shown_key_has_only_its_end() {
        assert_eq!(masked("secret-key-1234"), "****1234");
        assert_eq!(masked("é"), "****é");
    }

    #[test]
    fn a_size_is_rounded_to_megabytes() {
        assert_eq!(megabytes(None, 104_857_600), 100);
        assert_eq!(megabytes(Some(1_600_000), 0), 2);
    }
}
