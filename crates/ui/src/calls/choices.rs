//! What somebody chose of how calls look and sound around them. How a call itself sounds
//! and is sent is in [`CallSettings`](veyvox_call::settings::CallSettings).

use serde::{Deserialize, Serialize};

/// The bounds of the time in which a second click makes a double click.
pub(crate) const CLICK_DELAY: std::ops::RangeInclusive<u16> = 100..=1000;

/// Where the pictures of a call are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Layout {
    /// All as large as each other.
    #[default]
    Grid,
    /// One large, and the others in a strip below.
    Stage,
    /// The same with the strip on the right.
    StageSide,
}

impl Layout {
    /// Whether the small tiles are on the right of a large one, and not below it.
    pub(crate) const fn is_beside(self) -> bool {
        matches!(self, Self::StageSide)
    }
}

/// Which of the own pictures are hidden here. Others see them as before.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct OwnView {
    pub(crate) hides_tile: bool,
    pub(crate) hides_screen: bool,
}

/// Kept for this account on this device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "they are chosen independently"
)]
pub(crate) struct Choices {
    /// How the microphone was when the app ended.
    pub(crate) is_muted: bool,
    pub(crate) is_deafened: bool,
    pub(crate) layout: Layout,
    pub(crate) own_view: OwnView,
    /// Whether `own_view` is kept when a call ends.
    pub(crate) remembers_own_view: bool,
    /// Whether people without a picture are left out.
    pub(crate) only_pictures: bool,
    /// Whether a call floats over everything else while one is elsewhere in the app.
    pub(crate) floats: bool,
    /// Whether a click on a voice channel asks before it joins.
    pub(crate) asks_to_join: bool,
    /// In milliseconds.
    pub(crate) click_delay: u16,
    /// How loud the sounds of the app are, in percent.
    pub(crate) effects_volume: u16,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            is_muted: false,
            is_deafened: false,
            layout: Layout::Grid,
            own_view: OwnView::default(),
            remembers_own_view: false,
            only_pictures: false,
            floats: true,
            asks_to_join: false,
            click_delay: 250,
            effects_volume: 100,
        }
    }
}

impl Choices {
    /// What is kept on the disk.
    pub(super) fn to_keep(&self) -> Self {
        let own_view = if self.remembers_own_view {
            self.own_view
        } else {
            OwnView::default()
        };
        Self {
            own_view,
            ..self.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_own_pictures_are_only_kept_if_somebody_wants_that() {
        let hidden = Choices {
            own_view: OwnView {
                hides_tile: true,
                hides_screen: true,
            },
            ..Choices::default()
        };
        assert_eq!(hidden.to_keep().own_view, OwnView::default());

        let remembered = Choices {
            remembers_own_view: true,
            ..hidden
        };
        assert_eq!(remembered.to_keep(), remembered);
    }

    #[test]
    fn what_an_older_version_kept_is_filled_up() {
        let kept: Choices = serde_json::from_str(r#"{"layout":"stage-side"}"#).unwrap();

        let expected = Choices {
            layout: Layout::StageSide,
            ..Choices::default()
        };
        assert_eq!(kept, expected);
    }
}
