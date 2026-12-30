//! What this account tells others it does: what the computer found out, and what the
//! person made of it.
//!
//! Nothing here looks at a clock, disk or network.

mod choices;
mod icons;

use std::time::Duration;

use veyvox_protocol::{Activity, ActivityAssets, ActivityKind};

pub use choices::{GameChoices, ManualGame, game_key, move_by, move_to};
pub use icons::GameIcons;

use crate::world::activities::at;

/// The most activities the server takes.
const MOST: usize = 5;
/// The longest name of a game, in UTF-16 units.
pub const LONGEST_NAME: usize = 128;
/// How long to wait before others are told. A game can be seen for a moment by another
/// name, or start another program before itself.
const DELAY: Duration = Duration::from_secs(5);
/// The same with something that plays, which others see go on.
const DELAY_OF_MUSIC: Duration = Duration::from_millis(500);

/// The server ignores what is told sooner than this after the last time, unless something
/// ended. A bit more than it says, as messages do not all take the same time.
const PAUSE: i64 = 3250;

/// How long to wait before others are told about this. `last` is when they were told
/// something the last time.
#[must_use]
pub fn delay(activities: &[Activity], last: Option<i64>, now: i64) -> Duration {
    if activities.is_empty() {
        // That something is over is told at once.
        return Duration::ZERO;
    }

    let plays = activities
        .iter()
        .any(|activity| activity.playback.is_some());
    let usual = if plays { DELAY_OF_MUSIC } else { DELAY };
    let pause = last.map_or(0, |last| (last + PAUSE - now).clamp(0, PAUSE));
    usual.max(Duration::from_millis(pause.unsigned_abs()))
}

/// What is told of what the computer found out, but for names and pictures: those go by
/// the name the computer knows a game by. How far something is, is as of `now`.
#[must_use]
pub fn chosen(detected: &[Activity], choices: &GameChoices, now: i64) -> Vec<Activity> {
    let mut activities = choices.apply(detected);
    activities.truncate(MOST);
    for activity in &mut activities {
        let start = activity.timestamps.and_then(|times| times.start);
        if let (Some(playback), Some(start)) = (activity.playback, start) {
            activity.playback = Some(at(playback, start, now));
        }
    }

    activities
}

/// The games among these that have no picture of their own.
pub fn without_picture(activities: &[Activity]) -> impl Iterator<Item = &str> {
    let games = activities
        .iter()
        .filter(|activity| activity.kind == ActivityKind::Playing);
    games
        .filter(|game| !has_picture(game))
        .map(|game| game.name.as_str())
}

/// What goes to the server: with the pictures it has of games, and with the names the
/// person wants others to see.
#[must_use]
pub fn finished(
    mut activities: Vec<Activity>,
    icons: &GameIcons,
    choices: &GameChoices,
) -> Vec<Activity> {
    for game in &mut activities {
        if game.kind != ActivityKind::Playing {
            continue;
        }
        if let Some(url) = icons.url(&game.name).filter(|_| !has_picture(game)) {
            let assets = game.assets.get_or_insert_with(ActivityAssets::default);
            assets.large_image = Some(url.to_owned());
        }
        if let Some(name) = choices.name_for(&game.name) {
            name.clone_into(&mut game.name);
        }
    }

    activities
}

fn has_picture(activity: &Activity) -> bool {
    let picture = activity
        .assets
        .as_ref()
        .and_then(|assets| assets.large_image.as_ref());
    picture.is_some()
}

#[cfg(test)]
mod tests {
    use veyvox_protocol::{ActivityPlayback, ActivityTimestamps};

    use super::*;

    fn game(name: &str) -> Activity {
        Activity::new(ActivityKind::Playing, name.to_owned())
    }

    fn song() -> Activity {
        Activity {
            timestamps: Some(ActivityTimestamps {
                start: Some(1000),
                end: Some(61_000),
            }),
            playback: Some(ActivityPlayback {
                position_ms: 0,
                duration_ms: Some(60_000),
            }),
            ..Activity::new(ActivityKind::Listening, "Song".to_owned())
        }
    }

    #[test]
    fn music_is_told_sooner_than_games_and_the_end_at_once() {
        assert_eq!(delay(&[game("A")], None, 0), DELAY);
        assert_eq!(delay(&[game("A"), song()], None, 0), DELAY_OF_MUSIC);
        assert_eq!(delay(&[], Some(0), 0), Duration::ZERO);
    }

    #[test]
    fn nothing_is_told_so_soon_that_the_server_ignores_it() {
        let after = |ms: i64| delay(&[song()], Some(10_000), 10_000 + ms).as_millis();

        assert_eq!((after(0), after(2000), after(9000)), (3250, 1250, 500));
        assert_eq!(after(-60_000), 3250, "the clock was set back");
    }

    #[test]
    fn a_song_is_told_with_how_far_it_is_by_now() {
        let position = |now| {
            let told = chosen(&[song()], &GameChoices::default(), now);
            told[0].playback.map(|playback| playback.position_ms)
        };

        assert_eq!(position(6000), Some(5000));
        assert_eq!(position(99_000), Some(60_000));
    }

    #[test]
    fn no_more_is_told_than_the_server_takes() {
        let games: Vec<_> = (0..9).map(|number| game(&number.to_string())).collect();

        assert_eq!(chosen(&games, &GameChoices::default(), 0).len(), MOST);
    }

    #[test]
    fn games_have_the_picture_of_the_name_the_computer_knows() {
        let mut icons = GameIcons::default();
        icons.uploaded("A", "https://example.com/a.webp".to_owned(), 0);
        icons.uploaded("Song", "https://example.com/song.webp".to_owned(), 0);
        let mut choices = GameChoices::default();
        choices.rename("A", Some("Mine"));
        let with_own = Activity {
            assets: Some(ActivityAssets {
                large_image: Some("https://example.com/own.png".to_owned()),
                ..ActivityAssets::default()
            }),
            ..game("A")
        };

        let told = finished(
            vec![game("A"), with_own, song(), game("B")],
            &icons,
            &choices,
        );
        let told: Vec<_> = told
            .iter()
            .map(|activity| {
                let picture = activity
                    .assets
                    .as_ref()
                    .and_then(|it| it.large_image.as_deref());
                (activity.name.as_str(), picture)
            })
            .collect();
        let expected = [
            ("Mine", Some("https://example.com/a.webp")),
            ("Mine", Some("https://example.com/own.png")),
            ("Song", None),
            ("B", None),
        ];
        assert_eq!(told, expected);
    }

    #[test]
    fn only_games_without_a_picture_need_one() {
        let activities = [game("A"), song(), game("B")];

        assert_eq!(without_picture(&activities).collect::<Vec<_>>(), ["A", "B"]);
    }
}
