//! The sounds of a space.

use base64::{Engine as _, prelude::BASE64_STANDARD};
use reqwest::Method;
use serde_json::json;
use veyvox_domain::ids::{ConversationId, ItemId, SpaceId};
use veyvox_protocol::soundboard::{
    MAX_SOUND, Sound, SoundLabel, SoundUpload, Soundboard, SoundboardSettings,
};

use super::{Answer, Api, Failure, NotRead, SLOW_PATIENCE, read};

impl Api {
    /// The sounds of a space, newest first.
    ///
    /// # Errors
    ///
    /// Refused for whoever is not a member.
    pub async fn soundboard(&self, space: SpaceId) -> Answer<Soundboard> {
        self.get(&format!("/spaces/{space}/soundboard")).await
    }

    /// Decides what the space allows, and says what it allows then.
    ///
    /// # Errors
    ///
    /// Refused without the right to.
    pub async fn change_soundboard(
        &self,
        space: SpaceId,
        settings: SoundboardSettings,
    ) -> Answer<SoundboardSettings> {
        let path = format!("/spaces/{space}/soundboard/settings");
        self.ask(Method::PATCH, &path, Some(&settings)).await
    }

    /// Adds a sound: a WAV file with one channel and 16 bits at
    /// [`SOUND_RATE`](veyvox_protocol::soundboard::SOUND_RATE).
    ///
    /// # Errors
    ///
    /// `soundboard_full`, `soundboard_duration_limit`, `soundboard_disabled`,
    /// `soundboard_invalid_audio`, or `rate_limited`.
    pub async fn add_sound(&self, space: SpaceId, label: SoundLabel, file: &[u8]) -> Answer<Sound> {
        let upload = SoundUpload {
            label,
            audio: BASE64_STANDARD.encode(file),
        };
        let path = format!("/spaces/{space}/soundboard");
        self.ask_within(SLOW_PATIENCE, Method::POST, &path, Some(&upload))
            .await
    }

    /// Calls a sound something else.
    ///
    /// # Errors
    ///
    /// `soundboard_not_found`, `rate_limited`, or refused without the right to.
    pub async fn relabel_sound(
        &self,
        space: SpaceId,
        sound: ItemId,
        label: &SoundLabel,
    ) -> Answer<Sound> {
        let path = format!("/spaces/{space}/soundboard/{sound}");
        self.ask(Method::PATCH, &path, Some(label)).await
    }

    /// Removes a sound for everybody.
    ///
    /// # Errors
    ///
    /// `soundboard_not_found`, or refused without the right to.
    pub async fn remove_sound(&self, space: SpaceId, sound: ItemId) -> Answer<()> {
        let path = format!("/spaces/{space}/soundboard/{sound}");
        self.tell(Method::DELETE, &path, None::<&()>).await
    }

    /// Plays a sound for everybody in the call of a channel.
    ///
    /// # Errors
    ///
    /// `soundboard_voice_required`, `soundboard_muted`, `soundboard_deafened`,
    /// `rate_limited`, and everything that is wrong with the sound.
    pub async fn play_sound(
        &self,
        space: SpaceId,
        sound: ItemId,
        channel: ConversationId,
    ) -> Answer<()> {
        let path = format!("/spaces/{space}/soundboard/{sound}/play");
        let body = json!({ "channelId": channel });
        self.tell(Method::POST, &path, Some(&body)).await
    }

    /// The file of a sound.
    ///
    /// # Errors
    ///
    /// [`Failure::Unreadable`] if it is none or larger than any sound can be.
    pub async fn sound_file(&self, sound: &Sound) -> Answer<Vec<u8>> {
        if !is_sound_file(&sound.filename) {
            return Err(Failure::Unreadable);
        }
        let path = format!("/uploads/{}", sound.filename);
        let request = self.request(Method::GET, &path).timeout(SLOW_PATIENCE);
        let answer = Self::answered(request).await?;
        read(answer, MAX_SOUND)
            .await
            .map_err(|problem| match problem {
                NotRead::BrokenOff => Failure::Unreachable,
                NotRead::TooLarge => Failure::Unreadable,
            })
    }
}

/// Whether this is how the server calls such files, and no way out of their folder.
fn is_sound_file(name: &str) -> bool {
    name.strip_suffix(".wav")
        .is_some_and(|id| !id.is_empty() && id.bytes().all(|letter| letter.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case("123.wav", true)]
    #[case(".wav", false)]
    #[case("../1.wav", false)]
    #[case("1.mp3", false)]
    fn only_files_of_sounds_are_loaded(#[case] name: &str, #[case] is_one: bool) {
        assert_eq!(is_sound_file(name), is_one);
    }
}
