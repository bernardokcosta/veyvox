//! The players Windows knows.

use std::sync::Arc;

use tokio::sync::Notify;
use windows::{
    Foundation::TypedEventHandler,
    Media::{
        Control::{
            GlobalSystemMediaTransportControlsSession as Player,
            GlobalSystemMediaTransportControlsSessionManager as Players,
            GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
        },
        MediaPlaybackType,
    },
    core::{Result, RuntimeType},
};

use super::{
    super::{Track, netease},
    answer,
};

/// Between 1601, where times of Windows begin, and 1970, in steps of 100 nanoseconds.
const BEFORE_1970: i64 = 116_444_736_000_000_000;
const STEPS_PER_MILLISECOND: i64 = 10_000;

/// What a player tells Windows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Session {
    /// The id of the program.
    app: String,
    is_playing: bool,
    title: String,
    artist: String,
    is_video: bool,
    /// How far it was at a time, in milliseconds.
    position: Option<i64>,
    at: Option<i64>,
    length: Option<i64>,
}

impl Session {
    pub(super) fn is_netease(&self) -> bool {
        name_of(&self.app) == netease::NAME
    }

    /// Ours plays what other people say, which is nothing a person listens to.
    fn is_ours(&self) -> bool {
        self.app.to_lowercase().contains("veyvox")
    }

    fn track(&self, now: i64) -> Track {
        let since = self.at.map_or(0, |at| (now - at).max(0));
        let position = self.position.map(|position| position + since);

        Track {
            title: self.title.clone(),
            artist: self.artist.clone(),
            player: name_of(&self.app).to_owned(),
            length: self.length,
            position: position
                .map(|position| self.length.map_or(position, |length| position.min(length))),
            is_video: self.is_video,
            ..Track::default()
        }
    }
}

/// What a person listens to: of several players one that is no browser.
pub(super) fn choose(sessions: &[Session], now: i64) -> Option<Track> {
    let playing = || {
        let playing = sessions.iter().filter(|session| session.is_playing);
        playing.filter(|session| !session.title.is_empty() && !session.is_ours())
    };
    let music = playing().find(|session| !is_browser(name_of(&session.app)));

    music
        .or_else(|| playing().next())
        .map(|session| session.track(now))
}

/// What people call the program with an id. Unknown ones are called by their id.
fn name_of(app: &str) -> &str {
    const NAMES: [(&str, &str); 21] = [
        ("cloudmusic", netease::NAME),
        ("netease", netease::NAME),
        ("163", netease::NAME),
        ("qqmusic", "QQ Music"),
        ("spotify", "Spotify"),
        ("applemusic", "Apple Music"),
        ("music.ui", "Apple Music"),
        ("kugou", "KuGou"),
        ("kuwo", "Kuwo"),
        ("kwmusic", "Kuwo"),
        ("yandex", "Yandex Music"),
        ("foobar", "foobar2000"),
        ("aimp", "AIMP"),
        ("musicbee", "MusicBee"),
        ("edge", "Edge"),
        ("chrome", "Chrome"),
        ("firefox", "Firefox"),
        ("brave", "Brave"),
        ("opera", "Opera"),
        ("vivaldi", "Vivaldi"),
        ("", "Music"),
    ];

    let id = app.to_lowercase();
    let known = NAMES.iter().find(|(part, _)| {
        if part.is_empty() {
            id.is_empty()
        } else {
            id.contains(part)
        }
    });
    known.map_or(app, |(_, name)| name)
}

fn is_browser(name: &str) -> bool {
    matches!(
        name,
        "Chrome" | "Edge" | "Firefox" | "Brave" | "Opera" | "Vivaldi" | "Arc"
    )
}

/// All players, listened to until this is dropped.
pub(super) struct Sessions {
    all: Players,
    more: i64,
    listened: Vec<Listened>,
    changed: Arc<Notify>,
}

impl Sessions {
    /// `changed` is told about every change from then on.
    pub(super) async fn open(changed: &Arc<Notify>) -> Result<Self> {
        let all = answer(Players::RequestAsync()).await?;

        Ok(Self {
            more: all.SessionsChanged(&handler(changed))?,
            all,
            listened: Vec::new(),
            changed: Arc::clone(changed),
        })
    }

    /// Reads all players, and listens to those that are new.
    pub(super) async fn read(&mut self) -> Result<Vec<Session>> {
        let players: Vec<_> = self.all.GetSessions()?.into_iter().collect();
        self.listened
            .retain(|listened| players.contains(&listened.player));

        let mut sessions = Vec::new();
        for player in players {
            if !self
                .listened
                .iter()
                .any(|listened| listened.player == player)
            {
                // One that is closing already is none.
                self.listened
                    .extend(Listened::new(&player, &self.changed).ok());
            }
            sessions.extend(read(&player).await.ok());
        }

        Ok(sessions)
    }
}

impl Drop for Sessions {
    fn drop(&mut self) {
        let _ = self.all.RemoveSessionsChanged(self.more);
    }
}

/// A player that tells about its changes.
struct Listened {
    player: Player,
    media: i64,
    playback: i64,
    timeline: i64,
}

impl Listened {
    fn new(player: &Player, changed: &Arc<Notify>) -> Result<Self> {
        Ok(Self {
            media: player.MediaPropertiesChanged(&handler(changed))?,
            playback: player.PlaybackInfoChanged(&handler(changed))?,
            timeline: player.TimelinePropertiesChanged(&handler(changed))?,
            player: player.clone(),
        })
    }
}

impl Drop for Listened {
    fn drop(&mut self) {
        let _ = self.player.RemoveMediaPropertiesChanged(self.media);
        let _ = self.player.RemovePlaybackInfoChanged(self.playback);
        let _ = self.player.RemoveTimelinePropertiesChanged(self.timeline);
    }
}

fn handler<S, A>(changed: &Arc<Notify>) -> TypedEventHandler<S, A>
where
    S: RuntimeType + 'static,
    A: RuntimeType + 'static,
{
    let changed = Arc::clone(changed);
    TypedEventHandler::new(move |_, _| {
        changed.notify_one();
        Ok(())
    })
}

async fn read(player: &Player) -> Result<Session> {
    let about = player.GetPlaybackInfo()?;
    let mut session = Session {
        app: player.SourceAppUserModelId()?.to_string(),
        is_playing: about.PlaybackStatus()? == Status::Playing,
        ..Session::default()
    };
    // What does not play is not asked for more.
    if !session.is_playing {
        return Ok(session);
    }

    let kind = about.PlaybackType().and_then(|kind| kind.Value());
    session.is_video = kind.is_ok_and(|kind| kind == MediaPlaybackType::Video);
    if let Ok(media) = answer(player.TryGetMediaPropertiesAsync()).await {
        let text = |text: Result<windows::core::HSTRING>| text.unwrap_or_default().to_string();
        text(media.Title()).trim().clone_into(&mut session.title);
        text(media.Artist()).trim().clone_into(&mut session.artist);
    }
    if let Ok(timeline) = player.GetTimelineProperties() {
        let length = timeline.EndTime()?.Duration - timeline.StartTime()?.Duration;
        let at = timeline.LastUpdatedTime()?.UniversalTime - BEFORE_1970;
        session.length = Some(length / STEPS_PER_MILLISECOND).filter(|length| *length > 0);
        session.position = Some(timeline.Position()?.Duration / STEPS_PER_MILLISECOND);
        // Players that never told it are at the beginning of time.
        session.at = Some(at / STEPS_PER_MILLISECOND).filter(|at| *at > 0);
    }

    Ok(session)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn plays(app: &str, title: &str) -> Session {
        Session {
            app: app.to_owned(),
            is_playing: true,
            title: title.to_owned(),
            ..Session::default()
        }
    }

    #[rstest]
    #[case::music_before_a_browser(&[plays("chrome.exe", "Video"), plays("cloudmusic.exe", "Song")], Some("Song"))]
    #[case::only_a_browser(&[plays("chrome.exe", "Video")], Some("Video"))]
    #[case::paused(&[Session { is_playing: false, ..plays("cloudmusic.exe", "Song") }], None)]
    #[case::without_title(&[plays("spotify.exe", ""), plays("chrome.exe", "Video")], Some("Video"))]
    #[case::ours(&[plays("io.github.bernardokcosta.veyvox", "Veyvox"), plays("cloudmusic.exe", "Song")], Some("Song"))]
    #[case::only_ours(&[plays("Veyvox", "Veyvox")], None)]
    fn what_a_person_listens_to_is_chosen(
        #[case] sessions: &[Session],
        #[case] expected: Option<&str>,
    ) {
        let track = choose(sessions, 0);

        assert_eq!(track.map(|track| track.title).as_deref(), expected);
    }

    #[rstest]
    #[case::went_on(83_000, Some(1000), 6000, 88_000)]
    #[case::ended(238_000, Some(1000), 6000, 240_000)]
    #[case::time_unknown(83_000, None, 6000, 83_000)]
    #[case::clock_behind(83_000, Some(7000), 6000, 83_000)]
    fn a_position_goes_on_from_when_it_was_told(
        #[case] position: i64,
        #[case] at: Option<i64>,
        #[case] now: i64,
        #[case] expected: i64,
    ) {
        let session = Session {
            position: Some(position),
            at,
            length: Some(240_000),
            ..plays("spotify.exe", "Song")
        };

        assert_eq!(session.track(now).position, Some(expected));
    }

    #[rstest]
    #[case("cloudmusic.exe", "NetEase Cloud Music", false)]
    #[case("Netease.163Music_abc", "NetEase Cloud Music", false)]
    #[case("QQMusic.exe", "QQ Music", false)]
    #[case("Spotify.exe", "Spotify", false)]
    #[case("AppleMusic_abc123", "Apple Music", false)]
    #[case("MSEdge", "Edge", true)]
    #[case("Google.Chrome", "Chrome", true)]
    #[case("Other.exe", "Other.exe", false)]
    #[case("", "Music", false)]
    fn players_have_the_names_people_know(
        #[case] app: &str,
        #[case] expected: &str,
        #[case] browser: bool,
    ) {
        assert_eq!(
            (name_of(app), is_browser(name_of(app))),
            (expected, browser)
        );
    }
}
