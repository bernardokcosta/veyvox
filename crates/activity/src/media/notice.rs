//! What Spotify and Apple Music tell every program on macOS when something about what they
//! play changes.

use super::{News, Track, address};

/// The player that tells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Teller {
    Spotify,
    Music,
}

impl Teller {
    pub(super) const ALL: [Self; 2] = [Self::Spotify, Self::Music];

    /// The name of what it tells.
    pub(super) const fn notice(self) -> &'static str {
        match self {
            Self::Spotify => "com.spotify.client.PlaybackStateChanged",
            Self::Music => "com.apple.Music.playerInfo",
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Spotify => "Spotify",
            Self::Music => "Apple Music",
        }
    }
}

/// What a notice has under a name.
pub(super) trait Notice {
    fn text(&self, name: &str) -> Option<String>;
    fn number(&self, name: &str) -> Option<f64>;
}

/// A length in milliseconds that says it is in seconds: no song takes three hours, and
/// none ten seconds.
const NO_SECONDS: f64 = 10_000.0;

/// What a notice says. Nothing if it is about a player that is not the one that plays:
/// that somebody closes it does not stop the other.
pub(super) fn news(teller: Teller, notice: &impl Notice, playing: Option<Teller>) -> Option<News> {
    let text = |name| notice.text(name).unwrap_or_default().trim().to_owned();
    let title = text("Name");
    if text("Player State") != "Playing" || title.is_empty() {
        return (playing == Some(teller)).then_some(News::Silence);
    }

    let length = match teller {
        Teller::Spotify => notice.number("Duration").map(|length| {
            if length < NO_SECONDS {
                length * 1000.0
            } else {
                length
            }
        }),
        Teller::Music => notice.number("Total Time"),
    };
    let position = match teller {
        Teller::Spotify => notice.number("Playback Position"),
        Teller::Music => notice.number("Player Position"),
    };

    Some(News::Plays(Track {
        title,
        artist: text("Artist"),
        album: text("Album"),
        cover: None,
        length: length.and_then(milliseconds),
        position: position.and_then(|seconds| milliseconds(seconds * 1000.0)),
        player: teller.name().to_owned(),
        address: address::of_track(&text("Track ID")),
        is_video: false,
    }))
}

fn milliseconds(time: f64) -> Option<i64> {
    const LONGEST: f64 = 1e12;
    #[expect(clippy::cast_possible_truncation, reason = "it is in range")]
    (0.0..LONGEST).contains(&time).then_some(time as i64)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use serde_json::{Value, json};

    use super::*;

    impl Notice for Value {
        fn text(&self, name: &str) -> Option<String> {
            self.get(name)?.as_str().map(str::to_owned)
        }

        fn number(&self, name: &str) -> Option<f64> {
            self.get(name)?.as_f64()
        }
    }

    #[rstest]
    #[case::milliseconds(200_000.0)]
    #[case::seconds(200.0)]
    fn spotify_tells_what_it_plays(#[case] length: f64) {
        let notice = json!({
            "Player State": "Playing",
            "Name": "Song",
            "Artist": "Band",
            "Album": "Album",
            "Track ID": "spotify:track:abc",
            "Duration": length,
            "Playback Position": 12.5
        });

        let expected = Track {
            title: "Song".to_owned(),
            artist: "Band".to_owned(),
            album: "Album".to_owned(),
            length: Some(200_000),
            position: Some(12_500),
            player: "Spotify".to_owned(),
            address: Some("https://open.spotify.com/track/abc".to_owned()),
            ..Track::default()
        };
        assert_eq!(
            news(Teller::Spotify, &notice, None),
            Some(News::Plays(expected))
        );
    }

    #[test]
    fn apple_music_tells_what_it_plays() {
        let notice = json!({"Player State": "Playing", "Name": "Song", "Total Time": 200_000});

        let expected = Track {
            title: "Song".to_owned(),
            length: Some(200_000),
            player: "Apple Music".to_owned(),
            ..Track::default()
        };
        assert_eq!(
            news(Teller::Music, &notice, None),
            Some(News::Plays(expected))
        );
    }

    #[rstest]
    #[case::the_one_that_plays(Some(Teller::Music), Some(News::Silence))]
    #[case::another(Some(Teller::Spotify), None)]
    #[case::nothing_plays(None, None)]
    fn a_pause_only_stops_what_that_player_plays(
        #[case] playing: Option<Teller>,
        #[case] expected: Option<News>,
    ) {
        let notice = json!({"Player State": "Paused", "Name": "Song"});

        assert_eq!(news(Teller::Music, &notice, playing), expected);
    }
}
