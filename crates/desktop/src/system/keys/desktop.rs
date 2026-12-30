//! Keys that the desktop keeps, as with Wayland.

use std::collections::BTreeMap;

use tokio::sync::watch;
use veyvox_locale::Catalog;
use veyvox_native::files::Files;
use veyvox_platform::keys::portal::{News, Portal, Shortcut};
use veyvox_ui::{GlobalKeys, KeyAction, KeyPress, Portal as Progress};

use super::presses::Presses;

/// Its name among the things that are kept: there once somebody chose keys. From then on
/// the desktop is asked at every start, and shows nothing for it.
pub(crate) const NAME: &str = "desktop-keys";

/// What the desktop knows of the app.
pub(super) struct DesktopKeys {
    id: String,
    files: Files,
    state: watch::Sender<GlobalKeys>,
    presses: Presses,
    shortcuts: Vec<Shortcut<KeyAction>>,
    portal: Option<Portal<KeyAction>>,
}

impl DesktopKeys {
    pub(super) fn new(
        id: String,
        files: Files,
        state: watch::Sender<GlobalKeys>,
        presses: Presses,
    ) -> Self {
        state.send_replace(of_system(Progress::Idle, BTreeMap::new()));
        Self {
            id,
            files,
            state,
            presses,
            shortcuts: Vec::new(),
            portal: None,
        }
    }

    /// Names everything, and asks the desktop if somebody chose keys there before.
    pub(super) fn speak(&mut self, catalog: &Catalog) {
        self.shortcuts = shortcuts(catalog);
        if self.portal.is_none() && self.files.read(NAME).is_some() {
            self.ask();
        }
    }

    /// Asks the desktop, once more if it said no.
    pub(super) fn ask(&mut self) {
        let is_open = matches!(
            &*self.state.borrow(),
            GlobalKeys::OfSystem {
                portal: Progress::Pending | Progress::Ready,
                ..
            }
        );
        if is_open && let Some(portal) = &self.portal {
            return portal.refresh();
        }
        // The one before ends first: an app has one session.
        self.portal = None;
        let (state, presses) = (self.state.clone(), self.presses.clone());
        let files = self.files.clone();
        let tell = move |news| match news {
            News::Pending => {
                state.send_replace(of_system(Progress::Pending, BTreeMap::new()));
            }
            News::Ready(keys) => {
                files.write(NAME, "true".to_owned());
                state.send_replace(of_system(Progress::Ready, keys));
            }
            News::Unavailable => {
                state.send_replace(of_system(Progress::Unavailable, BTreeMap::new()));
            }
            News::Press(press) => presses.tell(KeyPress {
                action: press.action,
                is_down: press.is_down,
            }),
        };
        self.portal = Some(Portal::open(self.id.clone(), self.shortcuts.clone(), tell));
    }

    pub(super) fn look_again(&self) {
        if let Some(portal) = &self.portal {
            portal.refresh();
        }
    }
}

const fn of_system(portal: Progress, keys: BTreeMap<KeyAction, String>) -> GlobalKeys {
    GlobalKeys::OfSystem { portal, keys }
}

fn shortcuts(catalog: &Catalog) -> Vec<Shortcut<KeyAction>> {
    KeyAction::ALL
        .into_iter()
        .map(|action| {
            // The desktop remembers the keys by these.
            let (id, key) = match action {
                KeyAction::ToggleMute => ("toggleMute", "native:shortcut.toggleMute"),
                KeyAction::ToggleDeafen => ("toggleDeafen", "native:shortcut.toggleDeafen"),
                KeyAction::PushToTalk => ("pushToTalk", "native:shortcut.pushToTalk"),
                KeyAction::ToggleCamera => ("toggleCamera", "native:shortcut.toggleCamera"),
                KeyAction::ToggleScreenShare => {
                    ("toggleScreenShare", "native:shortcut.toggleScreenShare")
                }
                KeyAction::Disconnect => ("disconnect", "native:shortcut.disconnect"),
            };
            Shortcut {
                action,
                id,
                description: catalog.get(key).to_owned(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use veyvox_locale::Language;

    use super::*;

    #[test]
    fn every_key_has_a_name_that_people_can_read() {
        let shortcuts = shortcuts(&Catalog::load(Language::En));

        assert_eq!(shortcuts.len(), KeyAction::ALL.len());
        assert!(shortcuts.iter().all(|it| !it.description.contains(':')));
    }
}
