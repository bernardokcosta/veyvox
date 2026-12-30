//! Keys that do something in a call: wherever they are pressed if the computer can tell,
//! or else while the window is in front.

use std::collections::BTreeSet;

use dioxus::{html::input_data::MouseButton, prelude::*};
use veyvox_call::session::Session;

use super::{Phone, is_for_the_absent, use_call, use_phone};
use crate::{
    account::use_view,
    host::use_host,
    keys::{KeyAction, Keybind, button_number},
    settings::Settings,
    system::{GlobalKeys, KeyPress},
    watched::use_watched,
    windows::{Window, Windows, use_windows},
};

/// More keys than any shortcut has. A game cannot hold the whole keyboard down to hit one.
const MOST_KEYS: usize = 6;

/// The keys and buttons that are down in the window, and what is held because of them.
#[derive(Debug, Default)]
struct Held {
    keys: BTreeSet<String>,
    button: Option<u8>,
    actions: Vec<KeyAction>,
}

impl Held {
    fn press(&mut self, key: String, keybinds: &[Keybind]) -> Vec<KeyPress> {
        self.keys.insert(key);
        self.begin(keybinds, |keybind| keybind.button.is_none())
    }

    /// A key that a page passed on. It may only do what belongs to speaking: a page that is
    /// not trusted could press whatever it likes, and as much of it.
    fn press_in_page(&mut self, key: &str, keybinds: &[Keybind]) -> Vec<KeyPress> {
        if self.keys.len() >= MOST_KEYS {
            return Vec::new();
        }
        let allowed = keybinds.iter().filter(|it| is_about_speaking(it.action));
        let allowed: Vec<_> = allowed.cloned().collect();
        self.press(key.to_owned(), &allowed)
    }

    fn click(&mut self, button: u8, keybinds: &[Keybind]) -> Vec<KeyPress> {
        self.button = Some(button);
        self.begin(keybinds, |keybind| keybind.button == Some(button))
    }

    fn release(&mut self, key: &str, keybinds: &[Keybind]) -> Vec<KeyPress> {
        self.keys.remove(key);
        self.end(keybinds)
    }

    fn release_button(&mut self, keybinds: &[Keybind]) -> Vec<KeyPress> {
        self.button = None;
        self.end(keybinds)
    }

    /// The window is not in front any more, and nobody hears what is let go.
    fn release_all(&mut self) -> Vec<KeyPress> {
        let ended = std::mem::take(self).actions;
        ended.into_iter().map(|it| told(it, false)).collect()
    }

    fn has(&self, keybind: &Keybind) -> bool {
        let is_empty = keybind.keys.is_empty() && keybind.button.is_none();
        !is_empty
            && keybind.keys.iter().all(|key| self.keys.contains(key))
            && (keybind.button.is_none() || keybind.button == self.button)
    }

    fn begin(&mut self, keybinds: &[Keybind], counts: impl Fn(&Keybind) -> bool) -> Vec<KeyPress> {
        let mut begun = Vec::new();
        for keybind in keybinds {
            if counts(keybind) && self.has(keybind) && !self.actions.contains(&keybind.action) {
                self.actions.push(keybind.action);
                begun.push(told(keybind.action, true));
            }
        }
        begun
    }

    fn end(&mut self, keybinds: &[Keybind]) -> Vec<KeyPress> {
        let (held, ended): (Vec<_>, Vec<_>) = self.actions.iter().partition(|action| {
            keybinds
                .iter()
                .any(|keybind| keybind.action == **action && self.has(keybind))
        });
        self.actions = held;
        ended.into_iter().map(|it| told(it, false)).collect()
    }
}

const fn is_about_speaking(action: KeyAction) -> bool {
    matches!(
        action,
        KeyAction::PushToTalk | KeyAction::ToggleMute | KeyAction::ToggleDeafen
    )
}

const fn told(action: KeyAction, is_down: bool) -> KeyPress {
    KeyPress { action, is_down }
}

/// Whether the window has to hear keys itself.
const fn needs_window(keys: &GlobalKeys) -> bool {
    match keys {
        GlobalKeys::Missing
        | GlobalKeys::OnlyHere
        | GlobalKeys::NotAllowed
        | GlobalKeys::Failed => true,
        // With `OfSystem` the keys of the app do not count.
        GlobalKeys::Ready | GlobalKeys::OfSystem { .. } => false,
    }
}

/// Whether somebody chose a key that has to be held to speak.
fn has_push_to_talk(keys: &GlobalKeys, keybinds: &[Keybind]) -> bool {
    match keys {
        GlobalKeys::OfSystem { keys, .. } => keys.contains_key(&KeyAction::PushToTalk),
        _ => keybinds.iter().any(|it| it.action == KeyAction::PushToTalk),
    }
}

/// What the page hears of the keyboard and the mouse, for calls.
#[derive(Clone, Copy)]
pub(crate) struct CallKeys {
    held: CopyValue<Held>,
    settings: Signal<Settings>,
    /// Set while somebody is signed in and the keys count.
    act: CopyValue<Option<Callback<KeyPress>>>,
    /// Whether keys are pressed to choose them.
    are_chosen: CopyValue<bool>,
}

pub(crate) fn use_call_keys_provider(settings: Signal<Settings>) -> CallKeys {
    use_context_provider(|| CallKeys {
        held: CopyValue::new(Held::default()),
        settings,
        act: CopyValue::new(None),
        are_chosen: CopyValue::new(false),
    })
}

/// While `are_chosen`, pressing keys chooses them and does nothing in a call.
pub(crate) fn use_choosing_keys(are_chosen: bool) {
    let mut keys = use_context::<CallKeys>();
    use_effect(use_reactive!(|are_chosen| keys.are_chosen.set(are_chosen)));
    use_drop(move || keys.are_chosen.set(false));
}

impl CallKeys {
    /// A key went down on the page. `is_writing` if a field has the focus.
    pub(crate) fn press(mut self, event: &KeyboardEvent, is_writing: bool) {
        let held = Modifiers::CONTROL | Modifiers::ALT | Modifiers::META;
        let is_letter =
            matches!(event.key(), Key::Character(_)) && !event.modifiers().intersects(held);
        if event.is_auto_repeating() || (is_writing && is_letter) {
            return;
        }
        let keybinds = &self.settings.peek().keybinds;
        let pressed = self.held.write().press(event.code().to_string(), keybinds);
        self.tell(pressed);
    }

    pub(crate) fn release(mut self, event: &KeyboardEvent) {
        let keybinds = &self.settings.peek().keybinds;
        let let_go = self
            .held
            .write()
            .release(&event.code().to_string(), keybinds);
        self.tell(let_go);
    }

    /// The same for a page that had the keyboard, and handed this on.
    pub(crate) fn hear(mut self, code: &str, is_down: bool) {
        let keybinds = &self.settings.peek().keybinds;
        let told = if is_down {
            self.held.write().press_in_page(code, keybinds)
        } else {
            self.held.write().release(code, keybinds)
        };
        self.tell(told);
    }

    pub(crate) fn click(mut self, button: Option<MouseButton>) {
        if let Some(button) = button.and_then(button_number) {
            let keybinds = &self.settings.peek().keybinds;
            let pressed = self.held.write().click(button, keybinds);
            self.tell(pressed);
        }
    }

    pub(crate) fn unclick(mut self, button: Option<MouseButton>) {
        if button.and_then(button_number).is_some() {
            let keybinds = &self.settings.peek().keybinds;
            let let_go = self.held.write().release_button(keybinds);
            self.tell(let_go);
        }
    }

    fn release_all(mut self) {
        let let_go = self.held.write().release_all();
        self.tell(let_go);
    }

    fn tell(self, presses: Vec<KeyPress>) {
        let act = *self.act.peek();
        if let Some(act) = act {
            for press in presses {
                act.call(press);
            }
        }
    }
}

/// Does in the call what the keys are for.
pub(crate) fn use_call_keys() {
    let host = use_host();
    let phone = use_phone();
    let windows = use_windows();
    let mut keys = use_context::<CallKeys>();
    let settings = keys.settings;
    let states = host.clone();
    let global = use_watched(move || states.global_keys());
    let front = host.clone();
    let window = use_watched(move || front.window());

    let act = use_callback(move |press: KeyPress| {
        // What was held is let go all the same.
        if !press.is_down || !*keys.are_chosen.peek() {
            act_on(press, &phone, windows);
        }
    });
    let is_for_window = use_memo(move || needs_window(&global.read()));
    use_effect(move || {
        keys.release_all();
        keys.act.set(is_for_window().then_some(act));
    });
    use_drop(move || keys.act.set(None));
    let is_in_front = use_memo(move || window.read().is_in_front);
    use_effect(move || {
        if !is_in_front() {
            keys.release_all();
        }
    });

    let room = use_call(Session::room);
    let is_in_call = room.is_some();
    let _heard = use_resource(use_reactive!(|is_in_call| {
        let host = host.clone();
        async move {
            if !is_in_call {
                return;
            }
            loop {
                act.call(host.next_key().await);
            }
        }
    }));

    // Where nobody speaks there is nothing to hold a key for.
    let room = use_memo(use_reactive!(|room| room));
    let can_talk = use_view(move |world| {
        room().is_some_and(|room| room.is_direct || !is_for_the_absent(world, room.id))
    });
    let can_talk = can_talk.unwrap_or_default();
    let is_held_to_talk =
        use_memo(move || has_push_to_talk(&global.read(), &settings.read().keybinds))() && can_talk;
    use_effect(use_reactive!(|is_held_to_talk| {
        phone.act(|session, now| session.set_push_to_talk(is_held_to_talk, now));
    }));
}

fn act_on(press: KeyPress, phone: &Phone, windows: Windows) {
    let KeyPress { action, is_down } = press;
    if action == KeyAction::PushToTalk {
        phone.act(|session, now| session.hold_to_talk(is_down, now));
        return;
    }
    if !is_down || phone.session().peek().room().is_none() {
        return;
    }
    match action {
        KeyAction::PushToTalk => {}
        KeyAction::ToggleMute => phone.act(Session::toggle_mute),
        KeyAction::ToggleDeafen => phone.act(Session::toggle_deafen),
        KeyAction::ToggleCamera => phone.act(Session::toggle_camera),
        KeyAction::ToggleScreenShare => {
            if phone.session().peek().is_sharing() {
                phone.act(Session::stop_sharing);
            } else {
                windows.open(Window::ShareScreen);
            }
        }
        KeyAction::Disconnect => phone.act(Session::leave),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keybind(action: KeyAction, keys: &[&str], button: Option<u8>) -> Keybind {
        Keybind {
            action,
            keys: keys.iter().map(ToString::to_string).collect(),
            button,
            label: String::new(),
        }
    }

    #[test]
    fn keys_count_once_all_of_them_are_down_and_until_one_is_let_go() {
        let keybinds = [keybind(
            KeyAction::PushToTalk,
            &["ControlLeft", "KeyM"],
            None,
        )];
        let mut held = Held::default();

        assert_eq!(held.press("ControlLeft".to_owned(), &keybinds), []);
        let begun = held.press("KeyM".to_owned(), &keybinds);
        assert_eq!(begun, [told(KeyAction::PushToTalk, true)]);
        assert_eq!(held.press("KeyA".to_owned(), &keybinds), []);
        assert_eq!(held.release("KeyA", &keybinds), []);
        let ended = held.release("ControlLeft", &keybinds);
        assert_eq!(ended, [told(KeyAction::PushToTalk, false)]);
        assert_eq!(held.release("KeyM", &keybinds), []);
    }

    #[test]
    fn keys_from_a_page_only_do_what_belongs_to_speaking() {
        let keybinds = [
            keybind(KeyAction::PushToTalk, &["KeyM"], None),
            keybind(KeyAction::Disconnect, &["KeyD"], None),
        ];
        let mut held = Held::default();

        let begun = held.press_in_page("KeyM", &keybinds);
        assert_eq!(begun, [told(KeyAction::PushToTalk, true)]);
        assert_eq!(held.press_in_page("KeyD", &keybinds), []);
        let ended = held.release("KeyM", &keybinds);
        assert_eq!(ended, [told(KeyAction::PushToTalk, false)]);
    }

    #[test]
    fn a_page_cannot_hold_more_keys_than_a_hand() {
        let keybinds = [keybind(KeyAction::PushToTalk, &["KeyM"], None)];
        let mut held = Held::default();
        for key in 0..100 {
            held.press_in_page(&format!("Digit{key}"), &keybinds);
        }

        assert_eq!(held.keys.len(), MOST_KEYS);
        assert_eq!(held.press_in_page("KeyM", &keybinds), []);
    }

    #[test]
    fn a_button_of_the_mouse_can_need_a_key() {
        let keybinds = [keybind(KeyAction::ToggleMute, &["AltLeft"], Some(4))];
        let mut held = Held::default();

        assert_eq!(held.click(4, &keybinds), []);
        assert_eq!(held.release_button(&keybinds), []);
        held.press("AltLeft".to_owned(), &keybinds);
        assert_eq!(held.click(5, &keybinds), []);
        assert_eq!(
            held.click(4, &keybinds),
            [told(KeyAction::ToggleMute, true)]
        );
        assert_eq!(
            held.release_button(&keybinds),
            [told(KeyAction::ToggleMute, false)]
        );
    }

    #[test]
    fn nothing_stays_held_when_another_window_comes_to_the_front() {
        let keybinds = [keybind(KeyAction::PushToTalk, &["KeyV"], None)];
        let mut held = Held::default();
        held.press("KeyV".to_owned(), &keybinds);

        assert_eq!(held.release_all(), [told(KeyAction::PushToTalk, false)]);
        assert_eq!(held.release_all(), []);
        assert_eq!(
            held.press("KeyV".to_owned(), &keybinds),
            [told(KeyAction::PushToTalk, true)]
        );
    }

    #[test]
    fn a_choice_without_keys_is_never_held() {
        let keybinds = [keybind(KeyAction::Disconnect, &[], None)];
        assert_eq!(Held::default().press("KeyV".to_owned(), &keybinds), []);
    }

    #[test]
    fn where_the_system_keeps_the_keys_those_of_the_app_do_not_count() {
        let keybinds = [keybind(KeyAction::PushToTalk, &["KeyV"], None)];
        let of_system = |keys: &[KeyAction]| GlobalKeys::OfSystem {
            portal: crate::system::Portal::Ready,
            keys: keys.iter().map(|it| (*it, String::new())).collect(),
        };

        assert!(has_push_to_talk(&GlobalKeys::Ready, &keybinds));
        assert!(!has_push_to_talk(&of_system(&[]), &keybinds));
        assert!(has_push_to_talk(&of_system(&[KeyAction::PushToTalk]), &[]));
        assert!(!needs_window(&of_system(&[])));
        assert!(needs_window(&GlobalKeys::NotAllowed));
    }
}
