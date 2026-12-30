//! Which emojis somebody uses most, kept on this device.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{
    host::Host,
    settings::{load, save},
    text::emoji::{Emoji, by_name},
};

const NAME: &str = "emojis";
/// For whoever has not used any yet.
const AT_FIRST: [&str; 10] = [
    "+1",
    "grinning",
    "kissing_heart",
    "heart_eyes",
    "laughing",
    "stuck_out_tongue_winking_eye",
    "sweat_smile",
    "joy",
    "scream",
    "disappointed",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Frequent {
    /// How often each was chosen, by name.
    counts: BTreeMap<String, u32>,
    last: Option<String>,
    /// The skin tone, 0 for none.
    pub(super) tone: usize,
}

impl Default for Frequent {
    fn default() -> Self {
        let counts = (1..).take(AT_FIRST.len());
        let counts = counts.collect::<Vec<u32>>().into_iter().rev();
        Self {
            counts: AT_FIRST
                .map(str::to_owned)
                .into_iter()
                .zip(counts)
                .collect(),
            last: None,
            tone: 0,
        }
    }
}

impl Frequent {
    pub(super) fn load(host: &dyn Host) -> Self {
        load(host, NAME).unwrap_or_default()
    }

    pub(super) fn save(&self, host: &dyn Host) {
        save(host, NAME, self);
    }

    /// One more time.
    pub(super) fn add(&mut self, emoji: &Emoji) {
        let count = self.counts.entry(emoji.name.to_owned()).or_default();
        *count = count.saturating_add(1);
        self.last = Some(emoji.name.to_owned());
    }

    /// Those that were chosen most, and always the last one. The others are forgotten.
    pub(super) fn best(&mut self, most: usize) -> Vec<&'static Emoji> {
        self.counts.retain(|name, _| by_name(name).is_some());
        let mut names: Vec<(String, u32)> = self
            .counts
            .iter()
            .map(|(name, it)| (name.clone(), *it))
            .collect();
        names.sort_by(|(one, often), (other, less)| less.cmp(often).then_with(|| one.cmp(other)));

        let is_last = |(name, _): &(String, u32)| self.last.as_ref() == Some(name);
        let place = names.iter().position(is_last);
        if let Some(place) = place.filter(|place| *place >= most) {
            names.swap(place, most - 1);
        }
        names.truncate(most);
        let found = names.iter().filter_map(|(name, _)| by_name(name)).collect();
        self.counts = names.into_iter().collect();
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(frequent: &mut Frequent, most: usize) -> Vec<&'static str> {
        frequent.best(most).iter().map(|it| it.name).collect()
    }

    #[test]
    fn at_first_there_are_some_everybody_uses() {
        assert_eq!(names(&mut Frequent::default(), 20), AT_FIRST);
    }

    #[test]
    fn what_is_chosen_often_comes_first() {
        let mut frequent = Frequent::default();
        for _ in 0..12 {
            frequent.add(by_name("wave").unwrap());
        }

        assert_eq!(names(&mut frequent, 20)[..2], ["wave", "+1"]);
    }

    #[test]
    fn the_last_one_is_always_there_and_the_rest_is_forgotten() {
        let mut frequent = Frequent::default();
        frequent.add(by_name("wave").unwrap());

        assert_eq!(names(&mut frequent, 3), ["+1", "grinning", "wave"]);
        assert_eq!(frequent.counts.len(), 3);
    }

    #[test]
    fn a_name_nobody_knows_is_left_out() {
        let kept = r#"{ "counts": { "nobody": 9, "wave": 1 }, "tone": 2 }"#;
        let mut frequent: Frequent = serde_json::from_str(kept).unwrap();

        assert_eq!(names(&mut frequent, 20), ["wave"]);
        assert_eq!(frequent.tone, 2);
    }
}
