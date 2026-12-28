//! Short sounds of a space that its members play in a call.

use base64::{Engine as _, prelude::BASE64_STANDARD};
use serde::{Deserialize, Serialize};
use tokio::fs;
use veyvox_domain::{
    ids::{ConversationId, ItemId, SpaceId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::{ChannelKind, ErrorCode, ServerEvent};
use veyvox_store::{
    Write,
    rusqlite::{self, Connection, OptionalExtension, Row, params},
};

use crate::{App, Failure, Refusal, Result, clock, facts::Space, hub::Audience};

/// The largest sound, in bytes.
pub const MAX_SOUND: u64 = 20 * 1024 * 1024;
const MAX_SECONDS: f64 = 30.0;
const MIN_SECONDS: f64 = 0.1;
const MAX_SOUNDS: i64 = 100;
const MAX_NAME: usize = 48;
const MAX_EMOJI: usize = 16;
/// Every sound has this many samples a second, one channel and 16 bits.
const SAMPLE_RATE: u32 = 48_000;
const SAMPLE_SIZE: u16 = 2;
/// What stands before the samples in a file.
const HEADER: usize = 44;
/// A sound that was cut to the longest can be one sample over it.
const ONE_SAMPLE: f64 = 1.0 / 48_000.0;

/// What a space allows.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct SoundboardSettings {
    pub enabled: bool,
    pub allow_member_uploads: bool,
    pub max_duration_seconds: f64,
    pub max_sounds: i64,
}

impl Default for SoundboardSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            allow_member_uploads: true,
            max_duration_seconds: MAX_SECONDS,
            max_sounds: MAX_SOUNDS,
        }
    }
}

/// A sound of a space.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Sound {
    pub id: ItemId,
    pub space_id: SpaceId,
    pub uploader_id: UserId,
    pub name: String,
    pub emoji: String,
    /// The name of the uploaded file.
    pub filename: String,
    pub duration_seconds: f64,
    pub created_at: i64,
}

/// All of it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Soundboard {
    settings: SoundboardSettings,
    sounds: Vec<Sound>,
}

/// What people see of a sound.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[expect(missing_docs, reason = "the names say it")]
pub struct Label {
    pub name: String,
    pub emoji: String,
}

impl Label {
    fn check(self) -> Result<Self> {
        let label = Self {
            name: self.name.trim().to_owned(),
            emoji: self.emoji.trim().to_owned(),
        };
        let is_allowed = (1..=MAX_NAME).contains(&label.name.chars().count())
            && (1..=MAX_EMOJI).contains(&label.emoji.chars().count());
        if is_allowed {
            Ok(label)
        } else {
            Err(ErrorCode::ValidationFailed.into())
        }
    }
}

/// A sound on its way here.
#[derive(Clone, Deserialize)]
pub struct SoundUpload {
    /// What people see of it.
    #[serde(flatten)]
    pub label: Label,
    /// The WAV file in base64.
    pub audio: String,
}

impl App {
    /// The sounds of a space, newest first, for its members.
    ///
    /// # Errors
    ///
    /// Refuses with `space_not_found` or `not_space_member`.
    pub async fn soundboard(&self, user_id: UserId, space_id: SpaceId) -> Result<Soundboard> {
        self.space_for(user_id, space_id)?;
        self.store
            .read(move |connection| {
                let sounds = connection
                    .prepare_cached(
                        "SELECT * FROM soundboard_sounds WHERE space_id = ?1 ORDER BY created_at DESC, id DESC",
                    )?
                    .query_map([space_id], Sound::read)?
                    .collect::<Result<_, _>>()?;
                Ok::<_, Failure>(Soundboard {
                    settings: load_settings(connection, space_id)?,
                    sounds,
                })
            })
            .await
    }

    /// Decides what a space allows.
    ///
    /// # Errors
    ///
    /// Refuses with `space_not_found`, `not_space_member`, `missing_permission`, or
    /// `validation_failed` for what no space can allow.
    pub async fn change_soundboard(
        &self,
        user_id: UserId,
        space_id: SpaceId,
        settings: SoundboardSettings,
    ) -> Result<SoundboardSettings> {
        let space = self.space_for(user_id, space_id)?;
        self.require(&space, user_id, Permissions::MANAGE_SPACE)?;
        let is_possible = (MIN_SECONDS..=MAX_SECONDS).contains(&settings.max_duration_seconds)
            && (1..=MAX_SOUNDS).contains(&settings.max_sounds);
        if !is_possible {
            return Err(ErrorCode::ValidationFailed.into());
        }

        let app = self.clone();
        self.store
            .write(move |write| {
                write.execute(
                    "INSERT INTO soundboard_settings \
                       (space_id, enabled, allow_member_uploads, max_duration_seconds, max_sounds) \
                     VALUES (?1, ?2, ?3, ?4, ?5) \
                     ON CONFLICT (space_id) DO UPDATE SET \
                       enabled = excluded.enabled, allow_member_uploads = excluded.allow_member_uploads, \
                       max_duration_seconds = excluded.max_duration_seconds, max_sounds = excluded.max_sounds",
                    (
                        space_id,
                        settings.enabled,
                        settings.allow_member_uploads,
                        settings.max_duration_seconds,
                        settings.max_sounds,
                    ),
                )?;
                app.announce_soundboard(write, space_id);
                Ok(settings)
            })
            .await
    }

    /// Adds a sound to a space.
    ///
    /// # Errors
    ///
    /// Refuses with `space_not_found`, `not_space_member`, `missing_permission`,
    /// `soundboard_disabled`, `rate_limited`, `validation_failed` for a bad name,
    /// `soundboard_invalid_audio`, `soundboard_duration_limit` or `soundboard_full`.
    pub async fn add_sound(
        &self,
        user_id: UserId,
        space_id: SpaceId,
        upload: SoundUpload,
    ) -> Result<Sound> {
        self.check_sound_upload(user_id, space_id, |_| Ok(()))
            .await?;
        self.sound_uploads.take(user_id)?;
        let label = upload.label.check()?;
        let most = self.max_upload_size().await?.min(MAX_SOUND);
        let audio = BASE64_STANDARD
            .decode(upload.audio)
            .ok()
            .filter(|audio| u64::try_from(audio.len()).is_ok_and(|size| size <= most))
            .ok_or(ErrorCode::SoundboardInvalidAudio)?;
        let duration_seconds = duration(&audio)
            .filter(|seconds| *seconds >= MIN_SECONDS)
            .ok_or(ErrorCode::SoundboardInvalidAudio)?;
        self.check_sound_upload(user_id, space_id, move |settings| {
            check_duration(settings, duration_seconds)
        })
        .await?;

        let id = self.ids.next(ItemId::new);
        let sound = Sound {
            id,
            space_id,
            uploader_id: user_id,
            name: label.name,
            emoji: label.emoji,
            filename: format!("{id}.wav"),
            duration_seconds,
            created_at: clock::now(),
        };

        // The file first: whatever cleans up leaves new ones alone.
        let path = self.files.directory().join(&sound.filename);
        fs::create_dir_all(self.files.directory())
            .await
            .map_err(broken)?;
        let stored = match fs::write(&path, audio).await {
            Ok(()) => self.insert_sound(sound).await,
            Err(error) => Err(broken(error)),
        };
        if stored.is_err() {
            let _ = fs::remove_file(&path).await;
        }
        stored
    }

    async fn insert_sound(&self, sound: Sound) -> Result<Sound> {
        let app = self.clone();
        self.store
            .write(move |write| {
                // While the file was written, all of this can have changed.
                let settings = app.sound_settings_for(write, sound.uploader_id, sound.space_id)?;
                check_duration(&settings, sound.duration_seconds)?;
                write.execute(
                    "INSERT INTO soundboard_sounds \
                       (id, space_id, uploader_id, name, emoji, filename, duration_seconds, created_at) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        sound.id,
                        sound.space_id,
                        sound.uploader_id,
                        sound.name,
                        sound.emoji,
                        sound.filename,
                        sound.duration_seconds,
                        sound.created_at,
                    ],
                )?;
                app.announce_soundboard(write, sound.space_id);
                Ok(sound)
            })
            .await
    }

    async fn check_sound_upload(
        &self,
        user_id: UserId,
        space_id: SpaceId,
        check: impl FnOnce(&SoundboardSettings) -> Result<()> + Send + 'static,
    ) -> Result<()> {
        let app = self.clone();
        self.store
            .read(move |connection| check(&app.sound_settings_for(connection, user_id, space_id)?))
            .await
    }

    /// What a space allows, for somebody who may add one more sound to it.
    fn sound_settings_for(
        &self,
        connection: &Connection,
        user_id: UserId,
        space_id: SpaceId,
    ) -> Result<SoundboardSettings> {
        let space = self.space_for(user_id, space_id)?;
        let settings = load_settings(connection, space_id)?;
        if self
            .require(&space, user_id, Permissions::MANAGE_SPACE)
            .is_err()
        {
            let needed = if settings.allow_member_uploads {
                Permissions::ATTACH_FILES
            } else {
                Permissions::MANAGE_SPACE
            };
            self.require(&space, user_id, needed)?;
        }
        if !settings.enabled {
            return Err(ErrorCode::SoundboardDisabled.into());
        }

        let count: i64 = connection.query_row(
            "SELECT count(*) FROM soundboard_sounds WHERE space_id = ?1",
            [space_id],
            |row| row.get(0),
        )?;
        if count >= settings.max_sounds {
            return Err(Refusal::new(ErrorCode::SoundboardFull)
                .with("max", settings.max_sounds)
                .into());
        }
        Ok(settings)
    }

    /// Gives a sound another name and emoji. Whoever added it can, and whoever manages
    /// the space.
    ///
    /// # Errors
    ///
    /// Refuses with `space_not_found`, `not_space_member`, `soundboard_not_found`,
    /// `missing_permission`, `rate_limited`, or a bad name with `validation_failed`.
    pub async fn relabel_sound(
        &self,
        user_id: UserId,
        space_id: SpaceId,
        sound_id: ItemId,
        label: Label,
    ) -> Result<Sound> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let sound = app.sound_to_change(write, user_id, space_id, sound_id)?;
                let label = label.check()?;
                // Every member reads all sounds again after a change.
                app.sound_edits.take(user_id)?;

                write.execute(
                    "UPDATE soundboard_sounds SET name = ?2, emoji = ?3 WHERE id = ?1",
                    (sound_id, &label.name, &label.emoji),
                )?;
                app.announce_soundboard(write, space_id);
                Ok(Sound {
                    name: label.name,
                    emoji: label.emoji,
                    ..sound
                })
            })
            .await
    }

    /// Takes a sound away. Whoever added it can, and whoever manages the space.
    ///
    /// # Errors
    ///
    /// Refuses with `space_not_found`, `not_space_member`, `soundboard_not_found` or
    /// `missing_permission`.
    pub async fn delete_sound(
        &self,
        user_id: UserId,
        space_id: SpaceId,
        sound_id: ItemId,
    ) -> Result<()> {
        let app = self.clone();
        self.store
            .write(move |write| {
                let sound = app.sound_to_change(write, user_id, space_id, sound_id)?;
                write.execute("DELETE FROM soundboard_sounds WHERE id = ?1", [sound_id])?;
                app.discard_files(write, [sound.filename])?;
                app.announce_soundboard(write, space_id);
                Ok(())
            })
            .await
    }

    /// Plays a sound for everybody in a call who is not deafened.
    ///
    /// # Errors
    ///
    /// Refuses with `space_not_found`, `not_space_member` or `channel_not_found`, with
    /// `missing_permission`, `soundboard_voice_required`, `soundboard_muted` or
    /// `soundboard_deafened` for somebody who cannot be heard there, and with
    /// `soundboard_disabled`, `soundboard_not_found`, `soundboard_duration_limit` or
    /// `rate_limited`.
    pub async fn play_sound(
        &self,
        user_id: UserId,
        space_id: SpaceId,
        sound_id: ItemId,
        channel_id: ConversationId,
    ) -> Result<()> {
        let space = self.space_for(user_id, space_id)?;
        let is_voice = space
            .channels
            .get(&channel_id)
            .is_some_and(|channel| channel.kind == ChannelKind::Voice);
        if !is_voice {
            return Err(ErrorCode::ChannelNotFound.into());
        }
        for needed in [
            Permissions::VIEW_CHANNEL,
            Permissions::CONNECT,
            Permissions::SPEAK,
        ] {
            self.channel_with(user_id, channel_id, needed)?;
        }
        self.check_can_play_sound(user_id, channel_id)?;

        let sound = self
            .store
            .read(move |connection| {
                let settings = load_settings(connection, space_id)?;
                if !settings.enabled {
                    return Err(ErrorCode::SoundboardDisabled.into());
                }
                let sound = load_sound(connection, space_id, sound_id)?;
                check_duration(&settings, sound.duration_seconds)?;
                Ok::<_, Failure>(sound)
            })
            .await?;
        self.sound_plays.take(user_id)?;
        self.sounds_in_call
            .take(channel_id)
            .inspect_err(|_| self.sound_plays.refund(&user_id))?;

        let sound =
            serde_json::to_value(sound).map_err(|error| Failure::Broken(error.to_string()))?;
        self.tell_listeners(
            channel_id,
            &ServerEvent::SoundboardPlay {
                channel_id,
                space_id,
                sound,
            },
        );
        Ok(())
    }

    fn sound_to_change(
        &self,
        connection: &Connection,
        user_id: UserId,
        space_id: SpaceId,
        sound_id: ItemId,
    ) -> Result<Sound> {
        let space = self.space_for(user_id, space_id)?;
        let sound = load_sound(connection, space_id, sound_id)?;
        if sound.uploader_id != user_id {
            self.require(&space, user_id, Permissions::MANAGE_SPACE)?;
        }
        Ok(sound)
    }

    fn require(&self, space: &Space, user_id: UserId, needed: Permissions) -> Result<()> {
        if space
            .permissions(user_id, self.facts.is_admin(user_id))
            .allows(needed)
        {
            Ok(())
        } else {
            Err(Refusal::missing(needed).into())
        }
    }

    fn announce_soundboard(&self, write: &mut Write<'_>, space_id: SpaceId) {
        self.announce(
            write,
            Audience::Space(space_id),
            ServerEvent::SoundboardUpdated { space_id },
        );
    }
}

impl Sound {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get("id")?,
            space_id: row.get("space_id")?,
            uploader_id: row.get("uploader_id")?,
            name: row.get("name")?,
            emoji: row.get("emoji")?,
            filename: row.get("filename")?,
            duration_seconds: row.get("duration_seconds")?,
            created_at: row.get("created_at")?,
        })
    }
}

fn load_sound(connection: &Connection, space_id: SpaceId, sound_id: ItemId) -> Result<Sound> {
    let sound = connection
        .prepare_cached("SELECT * FROM soundboard_sounds WHERE id = ?1 AND space_id = ?2")?
        .query_row((sound_id, space_id), Sound::read)
        .optional()?;
    Ok(sound.ok_or(ErrorCode::SoundboardNotFound)?)
}

fn load_settings(connection: &Connection, space_id: SpaceId) -> Result<SoundboardSettings> {
    let stored = connection
        .prepare_cached(
            "SELECT enabled, allow_member_uploads, max_duration_seconds, max_sounds \
             FROM soundboard_settings WHERE space_id = ?1",
        )?
        .query_row([space_id], |row| {
            Ok(SoundboardSettings {
                enabled: row.get(0)?,
                allow_member_uploads: row.get(1)?,
                // Older ones allowed more.
                max_duration_seconds: row.get::<_, f64>(2)?.min(MAX_SECONDS),
                max_sounds: row.get(3)?,
            })
        })
        .optional()?;
    Ok(stored.unwrap_or_default())
}

fn check_duration(settings: &SoundboardSettings, seconds: f64) -> Result<()> {
    if seconds <= settings.max_duration_seconds + ONE_SAMPLE {
        return Ok(());
    }
    Err(Refusal::new(ErrorCode::SoundboardDurationLimit)
        .with("max", settings.max_duration_seconds)
        .into())
}

/// How many seconds a WAV file has, if it is one of the only kind there can be: the
/// client makes them so, and nothing else about them has to be believed.
fn duration(file: &[u8]) -> Option<f64> {
    let samples = file.len().checked_sub(HEADER).filter(|size| *size > 0)?;
    let samples = u32::try_from(samples).ok()?;
    let count = samples / u32::from(SAMPLE_SIZE);
    let is_whole = count * u32::from(SAMPLE_SIZE) == samples;

    let mut expected = Vec::with_capacity(HEADER);
    expected.extend(b"RIFF");
    expected.extend((samples.checked_add(36)?).to_le_bytes());
    expected.extend(b"WAVEfmt ");
    expected.extend(16_u32.to_le_bytes());
    // Plain samples, one channel.
    expected.extend(1_u16.to_le_bytes());
    expected.extend(1_u16.to_le_bytes());
    expected.extend(SAMPLE_RATE.to_le_bytes());
    expected.extend((SAMPLE_RATE * u32::from(SAMPLE_SIZE)).to_le_bytes());
    expected.extend(SAMPLE_SIZE.to_le_bytes());
    expected.extend((SAMPLE_SIZE * 8).to_le_bytes());
    expected.extend(b"data");
    expected.extend(samples.to_le_bytes());

    (is_whole && file.starts_with(&expected)).then(|| f64::from(count) / f64::from(SAMPLE_RATE))
}

#[expect(clippy::needless_pass_by_value, reason = "map_err passes it so")]
fn broken(error: std::io::Error) -> Failure {
    Failure::Broken(format!("a sound cannot be stored: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(samples: u32) -> Vec<u8> {
        let size = samples * 2;
        let mut file = b"RIFF".to_vec();
        file.extend((size + 36).to_le_bytes());
        file.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        file.extend(48_000_u32.to_le_bytes());
        file.extend(96_000_u32.to_le_bytes());
        file.extend(b"\x02\0\x10\0data");
        file.extend(size.to_le_bytes());
        file.resize(file.len() + usize::try_from(size).unwrap(), 0);
        file
    }

    #[test]
    fn a_sound_lasts_as_long_as_its_samples() {
        assert_eq!(duration(&wav(24_000)), Some(0.5));
    }

    #[test]
    fn a_file_that_says_something_else_than_it_is_has_no_duration() {
        let good = wav(100);
        assert_eq!(duration(&good[..HEADER]), None);
        assert_eq!(duration(&good[..good.len() - 1]), None);
        assert_eq!(duration(b"RIFF"), None);
        for place in 0..HEADER {
            let mut file = good.clone();
            file[place] ^= 1;
            assert_eq!(duration(&file), None, "{place}");
        }
    }
}
