//! The menu `Edit` of macOS. What it does is what the keys do, so it presses them.
//!
//! The keys themselves never get to the menu: it does not name them, and they go straight
//! to the window like all others.

use dioxus_native::winit::{
    event::{ElementState, KeyEvent, WindowEvent},
    keyboard::{Key, KeyCode, KeyLocation, ModifiersState, PhysicalKey, SmolStr},
};

/// A line of the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Edit {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
}

impl Edit {
    /// Everything that the window hears when somebody presses the keys for it.
    pub(super) fn events(self) -> Vec<WindowEvent> {
        let (letter, code) = match self {
            Self::Undo | Self::Redo => ("z", KeyCode::KeyZ),
            Self::Cut => ("x", KeyCode::KeyX),
            Self::Copy => ("c", KeyCode::KeyC),
            Self::Paste => ("v", KeyCode::KeyV),
            Self::SelectAll => ("a", KeyCode::KeyA),
        };
        let mut modifiers = ModifiersState::META;
        modifiers.set(ModifiersState::SHIFT, self == Self::Redo);
        let key = |state| WindowEvent::KeyboardInput {
            device_id: None,
            event: KeyEvent {
                physical_key: PhysicalKey::Code(code),
                logical_key: Key::Character(SmolStr::new(letter)),
                text: None,
                location: KeyLocation::Standard,
                state,
                repeat: false,
                text_with_all_modifiers: None,
                key_without_modifiers: Key::Character(SmolStr::new(letter)),
            },
            is_synthetic: false,
        };
        vec![
            WindowEvent::ModifiersChanged(modifiers.into()),
            key(ElementState::Pressed),
            key(ElementState::Released),
            WindowEvent::ModifiersChanged(ModifiersState::empty().into()),
        ]
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case(Edit::Undo, "z", ModifiersState::META)]
    #[case(Edit::Redo, "z", ModifiersState::META | ModifiersState::SHIFT)]
    #[case(Edit::Cut, "x", ModifiersState::META)]
    #[case(Edit::Copy, "c", ModifiersState::META)]
    #[case(Edit::Paste, "v", ModifiersState::META)]
    #[case(Edit::SelectAll, "a", ModifiersState::META)]
    fn a_line_presses_its_keys_and_lets_go_of_all_of_them(
        #[case] edit: Edit,
        #[case] letter: &str,
        #[case] held: ModifiersState,
    ) {
        let mut keys = Vec::new();
        let mut modifiers = Vec::new();
        for event in edit.events() {
            match event {
                WindowEvent::ModifiersChanged(now) => modifiers.push(now.state()),
                WindowEvent::KeyboardInput { event, .. } => {
                    assert_eq!(event.logical_key, Key::Character(SmolStr::new(letter)));
                    keys.push(event.state);
                }
                other => panic!("no key: {other:?}"),
            }
        }

        assert_eq!(keys, [ElementState::Pressed, ElementState::Released]);
        assert_eq!(modifiers, [held, ModifiersState::empty()]);
    }
}
