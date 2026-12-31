//! What somebody chose on this device.

use std::collections::{BTreeMap, BTreeSet};

use dioxus::prelude::*;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use veyvox_client::{Origin, api::Api};
use veyvox_locale::Language;
use veyvox_protocol::Terms;

use crate::{host::Host, keys::Keybind};

pub(crate) const NAME: &str = "settings";

/// What somebody chose on this device. What an older version does not know is left alone,
/// and what is missing or cannot be read is as it is at first.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// The address of the server.
    pub server: Option<String>,
    /// The code of the language, or that of the device.
    pub language: Option<String>,
    /// The colours.
    pub theme: Theme,
    /// How wide the spaces and channels are together.
    pub left_width: Option<u16>,
    /// How wide the list of members is.
    pub right_width: Option<u16>,
    /// Whether that list is closed.
    pub is_right_closed: bool,
    /// How large everything is.
    pub scale: Scale,
    /// Whether this device shows no notifications, although it could.
    pub without_notices: bool,
    /// Whether every message makes a sound, and not only those one is told about.
    pub every_message_sounds: bool,
    /// The keys that somebody chose for calls.
    pub keybinds: Vec<Keybind>,
    /// What was agreed to on this device, by the address of the server.
    pub accepted_terms: BTreeMap<String, Terms>,
    /// The servers that are not told what goes wrong here. It is a choice of the account, and
    /// this is for as long as nobody is signed in.
    pub without_reports: BTreeSet<String>,
}

/// How large everything is, in percent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(from = "u16", into = "u16")]
pub struct Scale(u16);

impl Scale {
    /// Those there are to choose from.
    pub(crate) const ALL: [Self; 9] = [
        Self(50),
        Self(75),
        Self(100),
        Self(125),
        Self(150),
        Self(175),
        Self(200),
        Self(225),
        Self(250),
    ];

    pub(crate) fn percent(self) -> u16 {
        self.0
    }

    /// How many times as large as usual.
    pub(crate) fn factor(self) -> f32 {
        f32::from(self.0) / 100.0
    }

    /// The next larger one, or the largest.
    pub(crate) fn larger(self) -> Self {
        let mut larger = Self::ALL.into_iter().filter(|scale| *scale > self);
        larger.next().unwrap_or(self)
    }

    /// The next smaller one, or the smallest.
    pub(crate) fn smaller(self) -> Self {
        let mut smaller = Self::ALL.into_iter().filter(|scale| *scale < self);
        smaller.next_back().unwrap_or(self)
    }
}

impl Default for Scale {
    fn default() -> Self {
        Self(100)
    }
}

impl From<u16> for Scale {
    /// What is not among [`Scale::ALL`] is as usual.
    fn from(percent: u16) -> Self {
        let scale = Self(percent);
        if Self::ALL.contains(&scale) {
            scale
        } else {
            Self::default()
        }
    }
}

impl From<Scale> for u16 {
    fn from(scale: Scale) -> Self {
        scale.0
    }
}

/// Which colours to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// Those of the device.
    #[default]
    Auto,
    /// Light on dark.
    Dark,
    /// Dark on light.
    Light,
}

impl Settings {
    /// Those of this device.
    #[must_use]
    pub fn load(host: &dyn Host) -> Self {
        load(host, NAME).unwrap_or_default()
    }

    pub(crate) fn save(&self, host: &dyn Host) {
        save(host, NAME, self);
    }

    /// The server that somebody chose, which hears of trouble only if they want it.
    pub(crate) fn server(&self, api: Api) -> Api {
        let is_silent = self.without_reports.contains(&api.origin().to_string());
        api.reports().choose(!is_silent);
        api
    }

    /// Remembers whether this server is told what goes wrong. Whether that is new.
    pub(crate) fn tell_of_trouble(&mut self, origin: &Origin, is_wanted: bool) -> bool {
        let origin = origin.to_string();
        if is_wanted {
            self.without_reports.remove(&origin)
        } else {
            self.without_reports.insert(origin)
        }
    }

    /// The language to show.
    #[must_use]
    pub fn language(&self, host: &dyn Host) -> Language {
        self.language
            .as_deref()
            .and_then(Language::from_tag)
            .unwrap_or_else(|| Language::best_of(host.languages()))
    }

    /// The colours to show.
    pub(crate) const fn is_light(&self, is_system_light: bool) -> bool {
        match self.theme {
            Theme::Auto => is_system_light,
            Theme::Dark => false,
            Theme::Light => true,
        }
    }
}

/// Something that was kept, if it can still be read.
pub(crate) fn load<T: DeserializeOwned>(host: &dyn Host, name: &str) -> Option<T> {
    let kept = host.load(name)?;
    serde_json::from_str(&kept)
        .inspect_err(|error| tracing::warn!(%error, name, "cannot read what was kept"))
        .ok()
}

/// Keeps something.
pub(crate) fn save<T: Serialize>(host: &dyn Host, name: &str, value: &T) {
    match serde_json::to_string(value) {
        Ok(text) => host.save(name, text),
        Err(error) => tracing::error!(%error, name, "cannot be written down"),
    }
}

/// The settings, to read and to change.
pub(crate) fn use_settings() -> Signal<Settings> {
    use_context()
}

/// Changes the settings and keeps them.
pub(crate) fn change(
    host: &dyn Host,
    mut settings: Signal<Settings>,
    change: impl FnOnce(&mut Settings),
) {
    settings.with_mut(change);
    settings.peek().save(host);
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case("{}", 100)]
    #[case(r#"{ "scale": 150 }"#, 150)]
    #[case(r#"{ "scale": 137 }"#, 100)]
    fn a_size_that_cannot_be_chosen_is_the_usual_one(#[case] kept: &str, #[case] percent: u16) {
        let settings: Settings = serde_json::from_str(kept).unwrap();
        assert_eq!(settings.scale.percent(), percent);
    }

    #[test]
    fn the_size_goes_in_steps_and_stops_at_its_ends() {
        let usual = Scale::default();
        assert_eq!(usual.larger().percent(), 125);
        assert_eq!(usual.smaller().percent(), 75);
        assert_eq!(Scale(250).larger(), Scale(250));
        assert_eq!(Scale(50).smaller(), Scale(50));
    }

    #[test]
    fn what_an_older_version_kept_is_still_read() {
        let kept = r#"{ "server": "https://example.com", "developerMode": true }"#;
        let settings: Settings = serde_json::from_str(kept).unwrap();

        assert_eq!(settings.server.as_deref(), Some("https://example.com"));
        assert!(!settings.without_notices);
        assert_eq!(settings.keybinds, []);
    }
}
