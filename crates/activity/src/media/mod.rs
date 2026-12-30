//! What plays: music and videos of other programs.
//!
//! Each system tells it when something changes, so nothing is asked again and again.

mod address;
#[cfg_attr(
    not(any(windows, test)),
    expect(dead_code, reason = "only a program for Windows needs it")
)]
pub(crate) mod netease;
#[cfg_attr(
    not(target_os = "macos"),
    expect(dead_code, reason = "only macOS tells it so")
)]
mod notice;
#[cfg_attr(windows, path = "windows/mod.rs")]
#[cfg_attr(target_os = "linux", path = "linux/mod.rs")]
#[cfg_attr(target_os = "macos", path = "macos.rs")]
mod system;

use veyvox_protocol::{
    Activity, ActivityAssets, ActivityKind, ActivityPlayback, ActivityTimestamps,
};

use crate::text::cut;

pub(crate) use system::{Listening, listen};

/// The longest text of an activity.
const LONGEST_TEXT: usize = 128;
/// The longest address in an activity.
const LONGEST_ADDRESS: usize = 512;
/// How far a player can be from where we think it is before it counts as a jump.
const TOLERANCE: i64 = 1500;

/// Something that plays.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Track {
    pub(crate) title: String,
    pub(crate) artist: String,
    pub(crate) album: String,
    /// The address of its cover.
    pub(crate) cover: Option<String>,
    /// How long it is, in milliseconds.
    pub(crate) length: Option<i64>,
    /// How far it is, in milliseconds.
    pub(crate) position: Option<i64>,
    /// What plays it.
    pub(crate) player: String,
    /// Where others can hear it.
    pub(crate) address: Option<String>,
    pub(crate) is_video: bool,
}

/// What a system tells about players.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum News {
    /// This plays now, and nothing else that matters.
    Plays(Track),
    /// Nothing plays.
    Silence,
    /// Something plays that is only known by the title of a window, and the player could
    /// tell more.
    PlaysHidden,
}

/// What plays and since when.
#[derive(Debug, Default)]
pub(crate) struct Player {
    playing: Option<Playing>,
}

#[derive(Debug)]
struct Playing {
    track: Track,
    /// When it would have begun, had it never been paused or moved.
    since: i64,
}

impl Player {
    /// Takes what a player tells. Whether that changes what others see.
    ///
    /// A player that tells that it is still where it should be changes nothing: others
    /// count on by themselves.
    pub(crate) fn hears(&mut self, news: News, now: i64) -> bool {
        let track = match news {
            News::Plays(track) if !track.title.is_empty() => track,
            News::Plays(_) | News::Silence => return self.playing.take().is_some(),
            News::PlaysHidden => return false,
        };

        let position = track.position.filter(|position| *position >= 0);
        let same = self
            .playing
            .as_mut()
            .filter(|playing| playing.is_same(&track));
        let Some(playing) = same else {
            self.playing = Some(Playing {
                since: now - position.unwrap_or_default(),
                track,
            });
            return true;
        };

        // Browsers tell the beginning again and again, wherever the video is.
        let jumped = position
            .filter(|position| *position > 0)
            .filter(|position| (now - position - playing.since).abs() > TOLERANCE);
        if let Some(position) = jumped {
            playing.since = now - position;
        }
        let new = Track {
            position: playing.track.position,
            // They also tell in turn that it is a video and that it is none.
            is_video: track.is_video || playing.track.is_video,
            ..track
        };
        let is_new = new != playing.track;
        playing.track = new;

        jumped.is_some() || is_new
    }

    /// What others see, with how far it is by now.
    pub(crate) fn activity(&self, now: i64) -> Option<Activity> {
        let Playing { track, since } = self.playing.as_ref()?;
        let kind = if track.is_video {
            ActivityKind::Watching
        } else {
            ActivityKind::Listening
        };
        let text = |text: &str| Some(cut(text, LONGEST_TEXT)).filter(|text| !text.is_empty());
        let length = track.length.filter(|length| *length > 0);
        let position = (now - since).max(0);

        Some(Activity {
            details: text(&track.artist),
            state: text(&track.album),
            timestamps: Some(ActivityTimestamps {
                start: Some(*since),
                end: length.map(|length| since + length),
            }),
            // Clocks differ from computer to computer, so others go by this.
            playback: Some(ActivityPlayback {
                position_ms: length.map_or(position, |length| position.min(length)),
                duration_ms: length,
            }),
            assets: Some(ActivityAssets {
                large_image: track
                    .cover
                    .clone()
                    .filter(|cover| cover.len() <= LONGEST_ADDRESS),
                large_text: text(&track.album),
                small_image: None,
                small_text: text(&track.player),
            }),
            url: track
                .address
                .clone()
                .filter(|address| address.len() <= LONGEST_ADDRESS),
            ..Activity::new(kind, cut(&track.title, LONGEST_TEXT))
        })
    }
}

impl Playing {
    fn is_same(&self, track: &Track) -> bool {
        let key = |track: &Track| {
            [
                track.player.clone(),
                track.title.clone(),
                track.artist.clone(),
            ]
        };
        key(&self.track) == key(track)
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const MINUTE: i64 = 60_000;

    fn track(position: Option<i64>) -> Track {
        Track {
            title: "Song".to_owned(),
            artist: "Band".to_owned(),
            length: Some(5 * MINUTE),
            position,
            player: "Player".to_owned(),
            ..Track::default()
        }
    }

    fn starts(player: &Player) -> i64 {
        let times = player.activity(0).and_then(|activity| activity.timestamps);
        times
            .and_then(|times| times.start)
            .expect("something plays")
    }

    #[test]
    fn a_track_becomes_an_activity() {
        let track = Track {
            album: "Album".to_owned(),
            cover: Some("https://example.com/cover.png".to_owned()),
            address: Some("https://open.spotify.com/track/1".to_owned()),
            ..track(Some(MINUTE))
        };
        let mut player = Player::default();
        assert!(player.hears(News::Plays(track), 10 * MINUTE));

        let expected = Activity {
            details: Some("Band".to_owned()),
            state: Some("Album".to_owned()),
            timestamps: Some(ActivityTimestamps {
                start: Some(9 * MINUTE),
                end: Some(14 * MINUTE),
            }),
            playback: Some(ActivityPlayback {
                position_ms: 2 * MINUTE,
                duration_ms: Some(5 * MINUTE),
            }),
            assets: Some(ActivityAssets {
                large_image: Some("https://example.com/cover.png".to_owned()),
                large_text: Some("Album".to_owned()),
                small_image: None,
                small_text: Some("Player".to_owned()),
            }),
            url: Some("https://open.spotify.com/track/1".to_owned()),
            ..Activity::new(ActivityKind::Listening, "Song".to_owned())
        };
        assert_eq!(player.activity(11 * MINUTE), Some(expected));
    }

    #[test]
    fn what_is_not_known_is_left_out() {
        let track = Track {
            title: "Video".to_owned(),
            is_video: true,
            ..Track::default()
        };
        let mut player = Player::default();
        player.hears(News::Plays(track), 1000);

        let activity = player.activity(3000).expect("an activity");
        assert_eq!(activity.kind, ActivityKind::Watching);
        assert_eq!(
            (&activity.details, &activity.state, &activity.url),
            (&None, &None, &None)
        );
        let playback = ActivityPlayback {
            position_ms: 2000,
            duration_ms: None,
        };
        assert_eq!(activity.playback, Some(playback));
    }

    #[test]
    fn a_track_never_goes_on_after_its_end() {
        let mut player = Player::default();
        player.hears(News::Plays(track(Some(0))), 0);

        let playback = player
            .activity(6 * MINUTE)
            .and_then(|activity| activity.playback);
        assert_eq!(
            playback.map(|playback| playback.position_ms),
            Some(5 * MINUTE)
        );
    }

    #[rstest]
    #[case::still_the_beginning(Some(0), 6000, false, 1000)]
    #[case::as_expected(Some(5000), 6000, false, 1000)]
    #[case::nearly_as_expected(Some(6400), 6000, false, 1000)]
    #[case::moved(Some(MINUTE), 6000, true, 6000 - MINUTE)]
    #[case::unknown(None, 6000, false, 1000)]
    fn only_a_jump_changes_when_a_track_began(
        #[case] position: Option<i64>,
        #[case] now: i64,
        #[case] changed: bool,
        #[case] expected: i64,
    ) {
        let mut player = Player::default();
        player.hears(News::Plays(track(Some(0))), 1000);

        assert_eq!(player.hears(News::Plays(track(position)), now), changed);
        assert_eq!(starts(&player), expected);
    }

    #[test]
    fn a_player_that_is_slowly_off_is_followed() {
        let mut player = Player::default();
        player.hears(News::Plays(track(Some(0))), 0);

        // At one and a half times the speed no single step is a jump.
        let changes = (1..=10)
            .filter(|second| player.hears(News::Plays(track(Some(second * 1500))), second * 1000));
        assert_eq!(changes.count(), 2);
    }

    #[test]
    fn another_track_begins_anew() {
        let mut player = Player::default();
        player.hears(News::Plays(track(Some(MINUTE))), MINUTE);
        let next = Track {
            title: "Next".to_owned(),
            ..track(Some(0))
        };

        assert!(player.hears(News::Plays(next), 2 * MINUTE));
        assert_eq!(starts(&player), 2 * MINUTE);
    }

    #[test]
    fn a_browser_that_changes_its_mind_shows_a_video() {
        let video = |is_video| {
            News::Plays(Track {
                is_video,
                ..track(Some(0))
            })
        };
        let mut player = Player::default();
        player.hears(video(false), 1000);

        assert!(player.hears(video(true), 8000));
        assert!(!player.hears(video(false), 16_000));
        assert_eq!(
            player.activity(0).map(|activity| activity.kind),
            Some(ActivityKind::Watching)
        );
        assert_eq!(starts(&player), 1000);
    }

    #[test]
    fn silence_ends_it_once() {
        let mut player = Player::default();
        assert!(!player.hears(News::Silence, 0));
        player.hears(News::Plays(track(None)), 0);

        assert!(player.hears(News::Silence, 1000));
        assert!(
            !player.hears(News::Plays(Track::default()), 1000),
            "no title, nothing to show"
        );
        assert_eq!(player.activity(1000), None);
    }

    #[test]
    fn long_texts_are_cut_and_long_addresses_left_out() {
        let track = Track {
            title: "x".repeat(300),
            cover: Some(format!("https://example.com/{}", "x".repeat(600))),
            ..track(None)
        };
        let mut player = Player::default();
        player.hears(News::Plays(track), 0);

        let activity = player.activity(0).expect("an activity");
        assert_eq!(activity.name.len(), 128);
        assert_eq!(activity.assets.and_then(|assets| assets.large_image), None);
    }
}
