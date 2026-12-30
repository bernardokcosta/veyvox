use crate::{BaseDocument, node::GeneratedTextInputEvent, util::ACTION_MOD};
use blitz_traits::events::{BlitzInputEvent, BlitzKeyEvent, DomEventData};
use blitz_traits::node_id::NodeId;
use keyboard_types::{Key, Modifiers, NamedKey};
use markup5ever::local_name;

pub(crate) fn handle_key_press(doc: &mut BaseDocument, target: NodeId, event: BlitzKeyEvent) {
    let commands = std::mem::take(&mut doc.key_commands);

    if event.key == Key::Named(NamedKey::Tab) {
        let backwards = event.modifiers.contains(Modifiers::SHIFT);
        if backwards {
            doc.focus_prev_node();
        } else {
            doc.focus_next_node();
        }
        return;
    }

    // Handle copy (Ctrl+C/Cmd+C) for text selection when no text input is focused
    if event.state.is_pressed() {
        let action_mod = event.modifiers.contains(ACTION_MOD);
        if action_mod {
            if let Key::Character(c) = &event.key {
                if c.to_lowercase() == "c" {
                    // Check if we have a text selection (and no focused text input)
                    let has_focused_text_input = doc.focus_node_id.is_some_and(|id| {
                        doc.get_node(id)
                            .and_then(|n| n.element_data())
                            .is_some_and(|e| e.text_input_data().is_some())
                    });

                    if !has_focused_text_input {
                        if let Some(text) = doc.get_selected_text() {
                            let _ = doc.shell_provider.set_clipboard_text(text);
                            return;
                        }
                    }
                }
            }
        }
    }

    if let Some(node_id) = doc.focus_node_id {
        if target != node_id {
            return;
        }

        let node = &mut doc.nodes[node_id];
        let Some(element_data) = node.element_data_mut() else {
            return;
        };

        if let Some(input_data) = element_data.text_input_data_mut() {
            let mut font_ctx = doc.font_ctx.lock().unwrap();
            // macOS knows best what its keys do. What it has no command for is left to us.
            let mut generated_event = None;
            for command in &commands {
                let done = input_data.apply_apple_standard_keybinding(
                    &mut font_ctx,
                    &mut doc.layout_ctx,
                    &*doc.shell_provider,
                    command,
                );
                generated_event = done.or(generated_event);
            }
            if generated_event.is_none() {
                generated_event = input_data.apply_keypress_event(
                    &mut font_ctx,
                    &mut doc.layout_ctx,
                    &*doc.shell_provider,
                    event,
                );
            }
            drop(font_ctx);

            if let Some(generated_event) = generated_event {
                doc.apply_generated_text_input_event(node_id, generated_event);
            }
        }
    }
}

impl BaseDocument {
    pub(crate) fn apply_generated_text_input_event(
        &mut self,
        node_id: NodeId,
        event: GeneratedTextInputEvent,
    ) {
        let node = &mut self.nodes[node_id];
        let element_data = node
            .element_data_mut()
            .expect("apply_generated_text_input_event called on a node that is not an element");
        let input_data = element_data
            .text_input_data_mut()
            .expect("apply_generated_text_input_event called on a node that is not a text input");

        match event {
            GeneratedTextInputEvent::Input => {
                let value = input_data.value().to_string();
                self.queue_ua_event(node_id, DomEventData::Input(BlitzInputEvent { value }));
                self.shell_provider.request_redraw();
            }
            GeneratedTextInputEvent::Select | GeneratedTextInputEvent::PreEditChange => {
                self.shell_provider.request_redraw();
            }
            GeneratedTextInputEvent::Submit => {
                // TODO: Generate submit event that can be handled by script
                implicit_form_submission(self, node_id);
            }
        }
    }
}

/// https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#field-that-blocks-implicit-submission
fn implicit_form_submission(doc: &BaseDocument, text_target: NodeId) {
    let Some(form_owner_id) = doc.controls_to_form.get(&text_target) else {
        return;
    };
    if doc
        .controls_to_form
        .iter()
        .filter(|(_control_id, form_id)| *form_id == form_owner_id)
        .filter_map(|(control_id, _)| doc.nodes[*control_id].element_data())
        .filter(|element_data| {
            element_data.attr(local_name!("type")).is_some_and(|t| {
                matches!(
                    t,
                    "text"
                        | "search"
                        | "email"
                        | "url"
                        | "tel"
                        | "password"
                        | "date"
                        | "month"
                        | "week"
                        | "time"
                        | "datetime-local"
                        | "number"
                )
            })
        })
        .count()
        > 1
    {
        return;
    }

    doc.submit_form(*form_owner_id, *form_owner_id);
}

#[cfg(test)]
mod tests {
    use blitz_traits::{
        SmolStr,
        events::{BlitzKeyEvent, KeyState, UiEvent},
        shell::{ColorScheme, Viewport},
    };
    use keyboard_types::{Code, Location};

    use super::*;
    use crate::{
        DocumentConfig, EventDriver, EventHandler, NoopEventHandler, UserAgentStylesheet, qual_name,
    };

    /// A page with a text field that has the focus and the caret behind `abc`.
    fn page() -> (BaseDocument, NodeId) {
        let mut doc = BaseDocument::new(DocumentConfig {
            viewport: Some(Viewport::new(400, 300, 1.0, ColorScheme::Light)),
            ..Default::default()
        });
        doc.add_user_agent_stylesheet(UserAgentStylesheet::parse(
            "html, textarea { display: block } textarea { width: 300px; height: 90px }",
        ));
        let root = doc.root_node().id;
        let mut mutator = doc.mutate();
        let html = mutator.create_element(qual_name!("html"), vec![]);
        let field = mutator.create_element(qual_name!("textarea"), vec![]);
        mutator.append_children(html, &[field]);
        mutator.append_children(root, &[html]);
        drop(mutator);
        doc.resolve(0.0);
        doc.set_focus_to(field);
        doc.with_text_input(field, |mut driver| {
            driver.insert_or_replace_selection("abc");
        });
        (doc, field)
    }

    /// What macOS says of a key, and then the key, as its windows get them.
    fn press(doc: &mut BaseDocument, handler: impl EventHandler, command: &str, key: Key) {
        let mut driver = EventDriver::new(doc, handler);
        driver.handle_ui_event(UiEvent::AppleStandardKeybinding(SmolStr::new(command)));
        driver.handle_ui_event(UiEvent::KeyDown(BlitzKeyEvent {
            key,
            code: Code::Unidentified,
            modifiers: Modifiers::empty(),
            location: Location::Standard,
            is_auto_repeating: false,
            is_composing: false,
            state: KeyState::Pressed,
            text: None,
        }));
    }

    fn state(doc: &mut BaseDocument, field: NodeId) -> (String, usize) {
        let input = doc.text_input_mut(field).unwrap();
        let caret = input.editor.raw_selection().focus().index();
        (input.value().to_owned(), caret)
    }

    #[test]
    fn a_key_with_a_command_of_macos_acts_once() {
        for (command, key, expected) in [
            ("moveLeft:", NamedKey::ArrowLeft, ("abc", 2)),
            ("deleteBackward:", NamedKey::Backspace, ("ab", 2)),
            ("insertNewline:", NamedKey::Enter, ("abc\n", 4)),
            // It has none for this one, and says so.
            ("noop:", NamedKey::ArrowLeft, ("abc", 2)),
        ] {
            let (mut doc, field) = page();
            press(&mut doc, NoopEventHandler, command, Key::Named(key));
            let (text, caret) = state(&mut doc, field);
            assert_eq!((text.as_str(), caret), expected, "{command}");
        }
    }

    #[test]
    fn a_key_that_the_page_uses_itself_changes_no_field() {
        struct Uses;
        impl EventHandler for Uses {
            fn handle_event(
                &mut self,
                _: &[NodeId],
                event: &mut blitz_traits::events::DomEvent,
                _: &mut dyn crate::Document,
                state: &mut blitz_traits::events::EventState,
            ) {
                if matches!(event.data, DomEventData::KeyDown(_)) {
                    state.prevent_default();
                }
            }
        }
        let (mut doc, field) = page();
        press(
            &mut doc,
            Uses,
            "insertNewline:",
            Key::Named(NamedKey::Enter),
        );
        assert_eq!(state(&mut doc, field), ("abc".to_owned(), 3));
        // Nothing of it is left for the next key.
        press(
            &mut doc,
            NoopEventHandler,
            "noop:",
            Key::Named(NamedKey::ArrowLeft),
        );
        assert_eq!(state(&mut doc, field), ("abc".to_owned(), 2));
    }
}
