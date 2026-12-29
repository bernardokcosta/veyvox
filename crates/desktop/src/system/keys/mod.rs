//! Keys that do something in a call, whatever window is in front.

#[cfg(target_os = "linux")]
pub(crate) mod desktop;
mod presses;

use std::cell::RefCell;

use tokio::sync::watch;
use veyvox_native::files::Files;
use veyvox_platform::{
    identity::Identity,
    keys::{Combination, Keys, KeysError, Press, is_allowed},
};
use veyvox_ui::{GlobalKeys, KeyAction, KeyPress, Keybind};

use self::presses::Presses;

/// Listens, or lets the desktop do it.
pub(crate) struct GlobalKeyboard {
    state: watch::Sender<GlobalKeys>,
    presses: Presses,
    source: RefCell<Source>,
}

/// Who knows about keys in other windows.
enum Source {
    /// Nobody.
    Missing,
    /// The app listens itself.
    Own {
        keys: Keys<KeyAction>,
        wanted: Vec<(KeyAction, Combination)>,
    },
    /// The desktop has keys of its own for what the app can do.
    #[cfg(target_os = "linux")]
    Desktop(desktop::DesktopKeys),
}

impl GlobalKeyboard {
    /// Hears nothing until [`Self::begin`].
    pub(super) fn new() -> Self {
        Self {
            state: watch::Sender::default(),
            presses: Presses::new(),
            source: RefCell::new(Source::Missing),
        }
    }

    /// Finds out who knows about keys. Still nobody listens.
    #[cfg_attr(
        not(target_os = "linux"),
        expect(
            unused_variables,
            reason = "only a desktop with keys of its own asks who it is"
        )
    )]
    pub(super) fn begin(&self, identity: &Identity, files: &Files) {
        #[cfg(target_os = "linux")]
        if veyvox_platform::keys::portal::is_needed() {
            let keys = desktop::DesktopKeys::new(
                identity.id.clone(),
                files.clone(),
                self.state.clone(),
                self.presses.clone(),
            );
            *self.source.borrow_mut() = Source::Desktop(keys);
            return;
        }
        let presses = self.presses.clone();
        let keys = Keys::new(move |press: Press<KeyAction>| {
            presses.tell(KeyPress {
                action: press.action,
                is_down: press.is_down,
            });
        });
        let wanted = Vec::new();
        *self.source.borrow_mut() = Source::Own { keys, wanted };
        self.follow_wanted();
    }

    pub(crate) fn state(&self) -> watch::Receiver<GlobalKeys> {
        self.state.subscribe()
    }

    pub(crate) fn next(&self) -> impl Future<Output = KeyPress> + use<> {
        self.presses.next()
    }

    /// Listens to these, in place of those before.
    pub(crate) fn follow(&self, keybinds: &[Keybind]) {
        if let Source::Own { wanted, .. } = &mut *self.source.borrow_mut() {
            *wanted = keybinds.iter().map(combination).collect();
        }
        self.follow_wanted();
    }

    /// Asks whoever has to say yes.
    pub(crate) fn allow(&self) {
        match &mut *self.source.borrow_mut() {
            Source::Missing => return,
            Source::Own { .. } => {
                // Whether they did is seen when they come back to the window.
                let _ = is_allowed(true);
            }
            #[cfg(target_os = "linux")]
            Source::Desktop(desktop) => return desktop.ask(),
        }
        self.follow_wanted();
    }

    /// Somebody came back to the window, maybe from the settings of the system.
    pub(super) fn look_again(&self) {
        #[cfg(target_os = "linux")]
        if let Source::Desktop(desktop) = &*self.source.borrow() {
            desktop.look_again();
        }
        if *self.state.borrow() == GlobalKeys::NotAllowed && is_allowed(false) {
            self.follow_wanted();
        }
    }

    /// The desktop shows what its keys are for in this language.
    #[cfg(target_os = "linux")]
    pub(super) fn speak(&self, catalog: &veyvox_locale::Catalog) {
        if let Source::Desktop(desktop) = &mut *self.source.borrow_mut() {
            desktop.speak(catalog);
        }
    }

    fn follow_wanted(&self) {
        let state = match &mut *self.source.borrow_mut() {
            Source::Own { keys, wanted } => {
                state_of(keys.follow(wanted.clone()), is_allowed(false))
            }
            Source::Missing => return,
            #[cfg(target_os = "linux")]
            Source::Desktop(_) => return,
        };
        self.state.send_if_modified(|before| {
            let is_new = *before != state;
            *before = state;
            is_new
        });
    }
}

/// Without any keys nobody listens, so it does not turn out then that it is not allowed.
fn state_of(followed: Result<(), KeysError>, is_allowed: bool) -> GlobalKeys {
    match followed {
        Ok(()) if is_allowed => GlobalKeys::Ready,
        Ok(()) | Err(KeysError::NotAllowed) => GlobalKeys::NotAllowed,
        Err(error) => {
            tracing::warn!(%error, "keys in other windows are not heard");
            GlobalKeys::Failed
        }
    }
}

fn combination(keybind: &Keybind) -> (KeyAction, Combination) {
    let combination = Combination {
        keys: keybind.keys.clone(),
        button: keybind.button,
    };
    (keybind.action, combination)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_known_before_any_key_is_chosen_that_somebody_has_to_allow_it() {
        assert_eq!(state_of(Ok(()), true), GlobalKeys::Ready);
        assert_eq!(state_of(Ok(()), false), GlobalKeys::NotAllowed);
        let refused = Err(KeysError::NotAllowed);
        assert_eq!(state_of(refused, true), GlobalKeys::NotAllowed);
    }

    #[test]
    fn a_keyboard_that_nobody_began_says_that_there_is_none() {
        let keyboard = GlobalKeyboard::new();
        keyboard.follow(&[]);
        keyboard.allow();

        assert_eq!(*keyboard.state().borrow(), GlobalKeys::Missing);
    }
}
