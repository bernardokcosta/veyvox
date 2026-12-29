//! Pictures of games that this account brought to the server.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// More games than anybody plays.
const MOST: usize = 500;
/// How long a game is not asked for again that has no picture.
const MISSED: i64 = 60 * 1000;
/// The server forgets a picture nobody brought for a year, so those of games that are
/// still played are brought again long before.
const RENEW: i64 = 30 * 24 * 60 * 60 * 1000;

/// Where the server has pictures of games, by the name the computer knows a game by.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameIcons {
    brought: HashMap<String, Brought>,
    /// When a game had no picture, or the server did not take it.
    #[serde(skip)]
    missed: HashMap<String, i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Brought {
    url: String,
    /// When, in milliseconds since 1970.
    at: i64,
}

impl GameIcons {
    /// Where the picture of a game is.
    #[must_use]
    pub fn url(&self, name: &str) -> Option<&str> {
        self.brought.get(name).map(|brought| brought.url.as_str())
    }

    /// Whether to bring the picture of a game: because the server has none, or because it
    /// was brought long ago.
    #[must_use]
    pub fn wants(&self, name: &str, now: i64) -> bool {
        let is_missed = self.missed.get(name).is_some_and(|at| now - at <= MISSED);
        let is_fresh = self
            .brought
            .get(name)
            .is_some_and(|brought| now - brought.at < RENEW);

        !is_missed && !is_fresh
    }

    /// The server has the picture of a game now.
    pub fn uploaded(&mut self, name: &str, url: String, now: i64) {
        self.missed.remove(name);
        self.brought
            .insert(name.to_owned(), Brought { url, at: now });
        forget_oldest(&mut self.brought, |brought| brought.at);
    }

    /// There is no picture of a game.
    pub fn missed(&mut self, name: &str, now: i64) {
        self.missed.insert(name.to_owned(), now);
        forget_oldest(&mut self.missed, |at| *at);
    }
}

fn forget_oldest<T>(games: &mut HashMap<String, T>, at: impl Fn(&T) -> i64) {
    if games.len() <= MOST {
        return;
    }

    let oldest = games.iter().min_by_key(|(_, game)| at(game));
    if let Some(name) = oldest.map(|(name, _)| name.clone()) {
        games.remove(&name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_brought_once_a_month() {
        let mut icons = GameIcons::default();
        assert!(icons.wants("A", 0));

        icons.uploaded("A", "https://example.com/a".to_owned(), 0);
        assert_eq!(icons.url("A"), Some("https://example.com/a"));
        assert!(!icons.wants("A", RENEW - 1));
        assert!(icons.wants("A", RENEW));
    }

    #[test]
    fn a_game_without_a_picture_is_left_alone_for_a_while() {
        let mut icons = GameIcons::default();
        icons.missed("A", 0);

        assert!(!icons.wants("A", MISSED));
        assert!(icons.wants("A", MISSED + 1));
        assert!(icons.wants("B", 0));
    }

    #[test]
    fn what_is_kept_is_where_pictures_are() {
        let mut icons = GameIcons::default();
        icons.uploaded("A", "https://example.com/a".to_owned(), 5);
        icons.missed("B", 5);

        let kept = serde_json::to_string(&icons).expect("JSON");
        let kept: GameIcons = serde_json::from_str(&kept).expect("the same");
        assert_eq!(kept.url("A"), Some("https://example.com/a"));
        assert!(kept.wants("B", 5));
    }

    #[test]
    fn the_oldest_are_forgotten() {
        let mut icons = GameIcons::default();
        for number in 0..=MOST {
            let at = i64::try_from(number).expect("small");
            icons.uploaded(&number.to_string(), String::new(), at);
        }

        assert_eq!((icons.url("0"), icons.url("1")), (None, Some("")));
    }
}
