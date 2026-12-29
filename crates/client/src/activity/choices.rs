//! What a person decided about the games others see them play.

use serde::{Deserialize, Serialize};
use veyvox_protocol::{Activity, ActivityKind};

use super::LONGEST_NAME;

/// Games a person can add.
const MOST_MANUAL: usize = 30;
/// Games that are remembered as hidden, in order, or by another name.
const MOST_KNOWN: usize = 200;
const LONGEST_PROCESS: usize = 256;

/// A game somebody added.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManualGame {
    /// What others see.
    pub name: String,
    /// The program it runs as. A game without one is shown until it is removed.
    pub process: Option<String>,
}

/// The games somebody added, hid, put in order, and called something else.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameChoices {
    manual: Vec<ManualGame>,
    /// By [`game_key`], like the others below.
    hidden: Vec<String>,
    /// The first is shown first.
    order: Vec<String>,
    /// The key of a game and the name others see. The one that was changed last is last.
    names: Vec<(String, String)>,
}

/// What a game is remembered by: it is the same in any letter case.
#[must_use]
pub fn game_key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// What is kept.
impl GameChoices {
    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Without what cannot be: what was kept can be from another version, or changed.
    #[must_use]
    pub fn sensible(self) -> Self {
        let mut manual = Vec::<ManualGame>::new();
        for game in self.manual {
            let is_new = |name: &String| !manual.iter().any(|known| is_same(&known.name, name));
            if let Some(name) = clean_name(&game.name).filter(is_new) {
                let process = game.process.as_deref().and_then(clean_process);
                manual.push(ManualGame { name, process });
            }
        }
        manual.truncate(MOST_MANUAL);
        let names = self.names.into_iter();
        let names = names.filter_map(|(key, name)| Some((key, clean_name(&name)?)));

        Self {
            manual,
            hidden: keys(&self.hidden),
            order: keys(&self.order),
            names: names
                .filter(|(key, _)| !key.is_empty())
                .take(MOST_KNOWN)
                .collect(),
        }
    }
}

fn keys(names: &[String]) -> Vec<String> {
    let mut keys = Vec::new();
    for key in names.iter().map(|name| game_key(name)) {
        if !key.is_empty() && !keys.contains(&key) {
            keys.push(key);
        }
    }

    keys.truncate(MOST_KNOWN);
    keys
}

/// A name in one line without too much space. Nothing if there is nothing left of it.
fn clean_name(name: &str) -> Option<String> {
    let name = name.replace(char::is_control, " ");
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut length = 0;
    let fitting = name.chars().take_while(|letter| {
        length += letter.len_utf16();
        length <= LONGEST_NAME
    });
    let name = fitting.collect::<String>().trim_end().to_owned();

    (!name.is_empty()).then_some(name)
}

fn clean_process(process: &str) -> Option<String> {
    let process = process.replace(char::is_control, "");
    let process: String = process.trim().chars().take(LONGEST_PROCESS).collect();

    (!process.is_empty()).then_some(process)
}

fn is_same(one: &str, other: &str) -> bool {
    game_key(one) == game_key(other)
}

/// Games somebody added.
impl GameChoices {
    /// Those they added, in the order they did.
    #[must_use]
    pub fn manual(&self) -> &[ManualGame] {
        &self.manual
    }

    /// Whether there is space for another.
    #[must_use]
    pub const fn has_space(&self) -> bool {
        self.manual.len() < MOST_MANUAL
    }

    /// Whether this is one they added.
    #[must_use]
    pub fn is_manual(&self, name: &str) -> bool {
        self.manual.iter().any(|game| is_same(&game.name, name))
    }

    /// Those the computer has to look for, each with its program.
    pub fn bound(&self) -> impl Iterator<Item = (&str, &str)> {
        let games = self.manual.iter();
        games.filter_map(|game| Some((game.name.as_str(), game.process.as_deref()?)))
    }

    /// Whether one is shown whatever runs.
    #[must_use]
    pub fn shows_always(&self) -> bool {
        self.manual.iter().any(|game| game.process.is_none())
    }

    /// Adds a game, in place of the one with that name. With too many the oldest goes.
    pub fn add(&mut self, name: &str, process: Option<&str>) {
        let Some(name) = clean_name(name) else {
            return;
        };

        self.manual.retain(|game| !is_same(&game.name, &name));
        if self.manual.len() >= MOST_MANUAL {
            self.manual.remove(0);
        }
        self.manual.push(ManualGame {
            name,
            process: process.and_then(clean_process),
        });
    }

    /// Calls one something else. It stays where it is, hidden if it was. Nothing happens
    /// if another one has that name.
    pub fn rename_manual(&mut self, from: &str, to: &str) {
        let Some(to) = clean_name(to) else {
            return;
        };
        if !is_same(from, &to) && self.is_manual(&to) {
            return;
        }
        let game = self
            .manual
            .iter_mut()
            .find(|game| is_same(&game.name, from));
        let Some(game) = game else {
            return;
        };

        game.name.clone_from(&to);
        for list in [&mut self.hidden, &mut self.order] {
            follow(list, &game_key(from), game_key(&to));
        }
    }

    /// Removes one. `is_running` is whether the computer sees a game with this name.
    ///
    /// One that has no program but is seen is a real game, which stays hidden and in its
    /// place. Everything else is only there because it was added. Gives back whether what
    /// is seen is only seen because of that, too.
    pub fn remove_manual(&mut self, name: &str, is_running: bool) -> bool {
        let Some(at) = self
            .manual
            .iter()
            .position(|game| is_same(&game.name, name))
        else {
            return false;
        };

        let is_bound = self.manual.remove(at).process.is_some();
        if is_bound || !is_running {
            let key = game_key(name);
            self.hidden.retain(|hidden| *hidden != key);
            self.order.retain(|ordered| *ordered != key);
        }
        is_bound
    }
}

/// A key is another one now. If that is there already, one of them goes.
fn follow(keys: &mut Vec<String>, from: &str, to: String) {
    if from == to {
        return;
    }

    if let Some(at) = keys.iter().position(|key| key == from) {
        keys[at] = to;
        let mut known = Vec::new();
        keys.retain(|key| {
            let is_new = !known.contains(key);
            known.push(key.clone());
            is_new
        });
    }
}

/// Which games are shown, in which order and by which name.
impl GameChoices {
    /// The keys of games that are not shown.
    #[must_use]
    pub fn hidden(&self) -> &[String] {
        &self.hidden
    }

    /// Whether a game is not shown.
    #[must_use]
    pub fn is_hidden(&self, name: &str) -> bool {
        self.hidden.contains(&game_key(name))
    }

    /// Hides a game, or shows it again.
    pub fn hide(&mut self, name: &str, is_hidden: bool) {
        let key = game_key(name);
        self.hidden.retain(|hidden| *hidden != key);
        if is_hidden && !key.is_empty() {
            if self.hidden.len() >= MOST_KNOWN {
                self.hidden.remove(0);
            }
            self.hidden.push(key);
        }
    }

    /// These keys in their order, those without one last.
    #[must_use]
    pub fn ordered(&self, mut keys: Vec<String>) -> Vec<String> {
        keys.sort_by_key(|key| self.place(key));
        keys
    }

    /// The order from now on, by key.
    pub fn set_order(&mut self, order: &[String]) {
        self.order = keys(order);
    }

    fn place(&self, key: &str) -> usize {
        let place = self.order.iter().position(|ordered| ordered == key);
        place.unwrap_or(usize::MAX)
    }

    /// The keys of games with another name, and that name.
    #[must_use]
    pub fn names(&self) -> &[(String, String)] {
        &self.names
    }

    /// What others see instead of the name of a game.
    #[must_use]
    pub fn name_for(&self, name: &str) -> Option<&str> {
        let key = game_key(name);
        let known = self.names.iter().find(|(known, _)| *known == key);
        known.map(|(_, name)| name.as_str())
    }

    /// Calls a game that was found something else, or by its own name again.
    pub fn rename(&mut self, game: &str, name: Option<&str>) {
        let key = game_key(game);
        self.names.retain(|(known, _)| *known != key);
        let name = name.and_then(clean_name).filter(|name| name != game.trim());
        let Some(name) = name.filter(|_| !key.is_empty()) else {
            return;
        };

        if self.names.len() >= MOST_KNOWN {
            self.names.remove(0);
        }
        self.names.push((key, name));
    }

    /// What is left of what the computer found, with what was added. Only games change:
    /// music stays where it is.
    #[must_use]
    pub(super) fn apply(&self, detected: &[Activity]) -> Vec<Activity> {
        let is_game = |activity: &Activity| activity.kind == ActivityKind::Playing;
        let is_found = |name: &str| {
            detected
                .iter()
                .any(|activity| is_game(activity) && is_same(&activity.name, name))
        };
        let always = self.manual.iter().filter(|game| game.process.is_none());
        let added = always
            .filter(|game| !is_found(&game.name))
            .map(|game| Activity::new(ActivityKind::Playing, game.name.clone()));
        let mut activities: Vec<_> = added.chain(detected.iter().cloned()).collect();
        activities.retain(|activity| !is_game(activity) || !self.is_hidden(&activity.name));

        let mut games: Vec<_> = activities
            .iter()
            .filter(|it| is_game(it))
            .cloned()
            .collect();
        games.sort_by_key(|game| self.place(&game_key(&game.name)));
        let places = activities.iter_mut().filter(|activity| is_game(activity));
        for (place, game) in places.zip(games) {
            *place = game;
        }

        activities
    }
}

/// Moves a key by one place, up or down. At the end nothing happens.
pub fn move_by(keys: &mut [String], key: &str, is_down: bool) {
    let Some(at) = keys.iter().position(|known| known == key) else {
        return;
    };

    let to = if is_down {
        at.checked_add(1)
    } else {
        at.checked_sub(1)
    };
    if let Some(to) = to.filter(|to| *to < keys.len()) {
        keys.swap(at, to);
    }
}

/// Moves a key to where another one is, which makes room.
pub fn move_to(keys: &mut Vec<String>, key: &str, target: &str) {
    let place = |wanted: &str| keys.iter().position(|known| known == wanted);
    if let (Some(from), Some(to)) = (place(key), place(target)) {
        let key = keys.remove(from);
        keys.insert(to, key);
    }
}

#[cfg(test)]
mod tests;
