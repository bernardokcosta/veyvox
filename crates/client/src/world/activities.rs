//! What people do, by the clock of this computer.

use veyvox_protocol::{Activity, ActivityPlayback, ActivityTimestamps};

/// How far a player can be from where we think it is before it counts as a jump.
const TOLERANCE: i64 = 2000;

/// The same activities with times of this clock. `known` is what the person did before.
///
/// Clocks of computers differ, sometimes by minutes. So of something that plays only how
/// far it is counts, and when it began follows from that.
pub(super) fn anchored(
    mut activities: Vec<Activity>,
    known: &[Activity],
    now: i64,
) -> Vec<Activity> {
    for activity in &mut activities {
        let Some(playback) = activity.playback else {
            continue;
        };

        let is_same = |it: &&Activity| it.kind == activity.kind && it.name == activity.name;
        let known = known.iter().find(is_same).and_then(start);
        let told = start(activity).filter(|start| *start > 0);
        let start = begin(playback, known.or(told), now);
        activity.timestamps = Some(ActivityTimestamps {
            start: Some(start),
            end: match playback.duration_ms {
                Some(length) => Some(start + length),
                None => activity.timestamps.and_then(|times| times.end),
            },
        });
        activity.playback = Some(at(playback, start, now));
    }

    activities
}

fn start(activity: &Activity) -> Option<i64> {
    activity.timestamps?.start
}

/// When something began that is so far now.
fn begin(playback: ActivityPlayback, expected: Option<i64>, now: i64) -> i64 {
    let position = playback.position_ms.max(0);
    let position = position.min(playback.duration_ms.unwrap_or(position));

    // Browsers tell the beginning again and again, wherever the video is.
    let is_expected = |start: &i64| position == 0 || (now - position - start).abs() <= TOLERANCE;
    expected.filter(is_expected).unwrap_or(now - position)
}

/// How far something is by now that began then.
pub(crate) fn at(playback: ActivityPlayback, start: i64, now: i64) -> ActivityPlayback {
    let position = (now - start).max(0);

    ActivityPlayback {
        position_ms: position.min(playback.duration_ms.unwrap_or(position)),
        ..playback
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use veyvox_protocol::ActivityKind;

    use super::*;

    const NOW: i64 = 1_700_000_000_000;
    const LENGTH: i64 = 200_000;

    fn song(start: Option<i64>, position: i64) -> Activity {
        Activity {
            timestamps: Some(ActivityTimestamps { start, end: None }),
            playback: Some(ActivityPlayback {
                position_ms: position,
                duration_ms: Some(LENGTH),
            }),
            ..Activity::new(ActivityKind::Listening, "Song".to_owned())
        }
    }

    fn times(activity: Activity, known: &[Activity]) -> (i64, i64, i64) {
        let activity = anchored(vec![activity], known, NOW).remove(0);
        let times = activity.timestamps.expect("times");
        let position = activity.playback.expect("a position").position_ms;
        (
            times.start.expect("a start"),
            times.end.expect("an end"),
            position,
        )
    }

    #[rstest]
    #[case::nothing_known(None, None, 60_000, 60_000)]
    #[case::a_clock_that_is_right(None, Some(61_000), 60_000, 61_000)]
    #[case::a_clock_that_is_wrong(None, Some(600_000), 60_000, 60_000)]
    #[case::as_expected(Some(61_500), Some(0), 60_000, 61_500)]
    #[case::moved(Some(90_000), Some(0), 60_000, 60_000)]
    #[case::the_beginning_again(Some(90_000), Some(0), 0, 90_000)]
    #[case::before_the_beginning(None, None, -5, 0)]
    #[case::after_the_end(None, None, 900_000, LENGTH)]
    fn how_far_something_is_says_when_it_began(
        #[case] known_ago: Option<i64>,
        #[case] told_ago: Option<i64>,
        #[case] position: i64,
        #[case] expected_ago: i64,
    ) {
        let known: Vec<_> = known_ago
            .map(|ago| song(Some(NOW - ago), 0))
            .into_iter()
            .collect();
        let told = song(told_ago.map(|ago| NOW - ago), position);

        let start = NOW - expected_ago;
        assert_eq!(times(told, &known), (start, start + LENGTH, expected_ago));
    }

    #[test]
    fn another_song_begins_anew() {
        let mut known = song(Some(NOW - 90_000), 0);
        known.name = "Other".to_owned();

        assert_eq!(times(song(None, 0), &[known]).0, NOW);
    }

    #[test]
    fn a_game_stays_as_it_is() {
        let game = Activity {
            timestamps: Some(ActivityTimestamps {
                start: Some(5),
                end: None,
            }),
            ..Activity::new(ActivityKind::Playing, "Game".to_owned())
        };

        assert_eq!(anchored(vec![game.clone()], &[], NOW), [game]);
    }
}
