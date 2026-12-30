use std::ops::Range;

use blitz_traits::events::BlitzImeEvent;

use crate::{
    BaseDocument, local_name,
    NodeId,
    node::GeneratedTextInputEvent,
};

/// Veyvox: the text field that has the focus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocussedText {
    pub node: NodeId,
    pub text: String,
    /// What is selected, in bytes.
    pub selection: Range<usize>,
    pub is_multiline: bool,
    /// Its `inputmode`, or else its `type`.
    pub purpose: Option<String>,
}

impl BaseDocument {
    /// Veyvox: what somebody writes in, for a keyboard that has a copy of it.
    pub fn focussed_text(&self) -> Option<FocussedText> {
        let node = self.focus_node_id?;
        let element = self.nodes.get(node)?.element_data()?;
        let input = element.text_input_data()?;
        let purpose = element
            .attr(local_name!("inputmode"))
            .or_else(|| element.attr(local_name!("type")));
        Some(FocussedText {
            node,
            text: input.editor.raw_text().to_owned(),
            selection: input.editor.raw_selection().text_range(),
            is_multiline: input.is_multiline,
            purpose: purpose.map(str::to_owned),
        })
    }

    /// Veyvox: such a keyboard made something else of the text. Places that are not between two
    /// letters are moved to one that is.
    pub fn edit_focussed_text(&mut self, text: &str, selection: Range<usize>) {
        let Some(now) = self.focussed_text() else {
            return;
        };
        let has_changed = now.text != text;
        if !has_changed && now.selection == selection {
            return;
        }
        let place = |mut at: usize| {
            at = at.min(text.len());
            while !text.is_char_boundary(at) {
                at -= 1;
            }
            at
        };
        let (start, end) = (place(selection.start), place(selection.end));
        let before = self.text_input_mut(now.node).map(|input| input.moment());
        self.with_text_input(now.node, |mut driver| {
            if has_changed {
                driver.editor.set_text(text);
            }
            driver.move_to_byte(start);
            if end != start {
                driver.extend_selection_to_byte(end);
            }
        });
        if let Some(input) = self.text_input_mut(now.node)
            && let Some(before) = before
        {
            input.remember(before);
        }
        self.clamp_text_input_scroll(now.node);
        let event = if has_changed {
            GeneratedTextInputEvent::Input
        } else {
            GeneratedTextInputEvent::Select
        };
        self.apply_generated_text_input_event(now.node, event);
    }
}

pub(crate) fn handle_ime_event(doc: &mut BaseDocument, event: BlitzImeEvent) {
    if let Some(node_id) = doc.focus_node_id {
        let node = &mut doc.nodes[node_id];
        let text_input_data = node
            .data
            .downcast_element_mut()
            .and_then(|el| el.text_input_data_mut());
        if let Some(input_data) = text_input_data {
            let generated_event = input_data.apply_ime_event(
                &mut doc.font_ctx.lock().unwrap(),
                &mut doc.layout_ctx,
                event,
            );

            if let Some(generated_event) = generated_event {
                doc.apply_generated_text_input_event(node_id, generated_event);
            }

            #[cfg(feature = "tracing")]
            tracing::debug!(node_id = ?node_id, "Sent ime event");
        }
    }
}
