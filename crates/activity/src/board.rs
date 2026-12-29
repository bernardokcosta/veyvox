//! What somebody does, from everything that is found out about it.

use veyvox_protocol::{Activity, ActivityKind, ActivityTimestamps};

use crate::{
    detect::{Found, MOST, same_name},
    media::{News, Player},
};

/// Games that run, what a game tells, and what plays.
#[derive(Debug, Default)]
pub(crate) struct Board {
    games: Vec<Activity>,
    pushed: Option<Activity>,
    player: Player,
}

impl Board {
    /// These games run now. One that ran before keeps the time it was first seen.
    pub(crate) fn see(&mut self, games: &[Found], now: i64) {
        let before = std::mem::take(&mut self.games);
        let games = games.iter().map(|found| {
            let mut known = before.iter();
            let known =
                known.find(|game| game.kind == found.game.kind && game.name == found.game.name);
            known.cloned().unwrap_or_else(|| Activity {
                timestamps: Some(ActivityTimestamps {
                    start: Some(now),
                    end: None,
                }),
                ..Activity::new(found.game.kind, found.game.name.clone())
            })
        });
        self.games = games.collect();
    }

    /// A game tells this about itself, or nothing any more.
    pub(crate) fn push(&mut self, pushed: Option<Activity>) {
        self.pushed = pushed;
    }

    pub(crate) fn hear(&mut self, news: News, now: i64) {
        self.player.hears(news, now);
    }

    /// What somebody does, the most important first.
    ///
    /// What a game tells about itself says more than that it runs, so it is there instead
    /// of that. What plays comes last. A player that only runs plays nothing.
    pub(crate) fn activities(&self, now: i64) -> Vec<Activity> {
        let mut games = self.games.clone();
        if let Some(pushed) = &self.pushed {
            let is_it = |game: &Activity| {
                game.kind == pushed.kind && same_name(&game.name) == same_name(&pushed.name)
            };
            match games.iter_mut().find(|game| is_it(game)) {
                Some(game) => *game = pushed.clone(),
                None => games.insert(0, pushed.clone()),
            }
        }

        games.truncate(MOST);
        games.retain(|game| !matches!(game.kind, ActivityKind::Listening | ActivityKind::Watching));
        games.into_iter().chain(self.player.activity(now)).collect()
    }
}

/// Whether two lists say the same but for how far something is, which goes on by itself.
pub(crate) fn say_the_same(one: &[Activity], other: &[Activity]) -> bool {
    let is_same = |one: &Activity, other: &Activity| {
        let length = |activity: &Activity| activity.playback.map(|playback| playback.duration_ms);
        let still = Activity {
            playback: other.playback,
            ..one.clone()
        };
        length(one) == length(other) && still == *other
    };

    one.len() == other.len()
        && one
            .iter()
            .zip(other)
            .all(|(one, other)| is_same(one, other))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{library::Game, media::Track, processes::Process};

    fn found(kind: ActivityKind, name: &str) -> Found {
        Found {
            game: Game {
                id: name.to_owned(),
                name: name.to_owned(),
                kind,
            },
            process: Process::named(1, name),
        }
    }

    fn playing(name: &str) -> Found {
        found(ActivityKind::Playing, name)
    }

    fn told(name: &str) -> Activity {
        Activity {
            details: Some("Level 1".to_owned()),
            ..Activity::new(ActivityKind::Playing, name.to_owned())
        }
    }

    fn song() -> News {
        News::Plays(Track {
            title: "Song".to_owned(),
            ..Track::default()
        })
    }

    fn names(board: &Board) -> Vec<String> {
        let names = board
            .activities(0)
            .into_iter()
            .map(|activity| activity.name);
        names.collect()
    }

    #[test]
    fn a_game_keeps_the_time_it_was_first_seen() {
        let mut board = Board::default();
        board.see(&[playing("A")], 1000);
        board.see(&[playing("B"), playing("A")], 2000);

        let activities = board.activities(3000);
        let starts: Vec<_> = activities
            .iter()
            .map(|game| {
                (
                    game.name.as_str(),
                    game.timestamps.and_then(|times| times.start),
                )
            })
            .collect();
        assert_eq!(starts, [("B", Some(2000)), ("A", Some(1000))]);

        board.see(&[], 4000);
        board.see(&[playing("A")], 5000);
        let start = board.activities(5000)[0]
            .timestamps
            .and_then(|times| times.start);
        assert_eq!(start, Some(5000), "it was closed in between");
    }

    #[test]
    fn what_a_game_tells_stands_for_it() {
        let mut board = Board::default();
        board.see(&[playing("A"), playing("Honkai: Star Rail")], 0);

        board.push(Some(told("honkai star rail")));
        assert_eq!(names(&board), ["A", "honkai star rail"]);
        assert_eq!(board.activities(0)[1].details.as_deref(), Some("Level 1"));
        board.push(Some(told("Other")));
        assert_eq!(names(&board), ["Other", "A", "Honkai: Star Rail"]);
        board.push(None);
        assert_eq!(names(&board), ["A", "Honkai: Star Rail"]);
    }

    #[test]
    fn a_player_counts_only_while_it_plays() {
        let mut board = Board::default();
        board.see(&[found(ActivityKind::Listening, "Player"), playing("A")], 0);
        assert_eq!(names(&board), ["A"]);

        board.hear(song(), 0);
        assert_eq!(names(&board), ["A", "Song"]);
        board.hear(News::Silence, 0);
        assert_eq!(names(&board), ["A"]);
    }

    #[test]
    fn that_time_goes_by_is_no_change() {
        let mut board = Board::default();
        board.hear(song(), 0);
        let before = board.activities(0);

        assert!(say_the_same(&before, &board.activities(5000)));
        board.see(&[playing("A")], 5000);
        assert!(!say_the_same(&before, &board.activities(5000)));
    }
}
