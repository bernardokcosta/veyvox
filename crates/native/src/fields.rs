//! What the page says of its elements and does with them.

use std::{path::Path, rc::Rc};

use blitz_dom::{BaseDocument, NodeId, local_name};
use blitz_traits::events::{BlitzKeyEvent, DomEvent, DomEventData, EventDispatchSource, KeyState};
use dioxus::prelude::*;
use dioxus_native::NodeHandle;
use keyboard_types::{Code, Key, Location, Modifiers};
use veyvox_client::files::{Content, Outbound};
use veyvox_ui::{Field, TextEdit, TextSpot};

/// What is selected on the page this element is on.
#[must_use]
pub fn selected_text(element: &MountedData) -> Option<String> {
    let handle = element.downcast::<NodeHandle>()?;
    handle.try_doc()?.get_selected_text()
}

/// What the `title` says of what is under the mouse, on the page this element is on.
#[must_use]
pub fn title_under_mouse(element: &MountedData) -> Option<String> {
    let handle = element.downcast::<NodeHandle>()?;
    let document = handle.try_doc()?;
    let mut next = document.get_hover_node_id();
    while let Some(node) = next.and_then(|id| document.get_node(id)) {
        let title = node
            .element_data()
            .and_then(|it| it.attr(local_name!("title")));
        if let Some(title) = title {
            return Some(title.to_owned()).filter(|title| !title.is_empty());
        }
        next = node.parent;
    }
    None
}

/// The text field at this place, if it is one.
#[must_use]
pub fn field(element: &MountedData) -> Option<Field> {
    let handle = element.downcast::<NodeHandle>()?;
    let document = handle.try_doc()?;
    let node = document.get_node(handle.node_id())?;
    let input = node.element_data()?.text_input_data()?;
    let caret = input.editor.cursor_geometry(0.0);
    Some(Field {
        selection: input.editor.raw_selection().text_range(),
        scroll: input.scroll_offset,
        #[expect(clippy::cast_possible_truncation, reason = "no field is that wide")]
        caret_x: caret.map_or(0.0, |caret| caret.x0 as f32 / document.viewport().scale()),
    })
}

/// What there is a menu for at this place of the page this element is on.
#[must_use]
pub fn text_at(page: &Rc<MountedData>, x: f64, y: f64) -> Option<TextSpot> {
    let handle = page.downcast::<NodeHandle>()?.clone();
    let field = {
        let document = handle.try_doc()?;
        #[expect(clippy::cast_possible_truncation, reason = "no page is that large")]
        let hit = document.hit(x as f32, y as f32)?.node_id;
        possible(&document, hit).map(|possible| (hit, possible))
    };
    let Some((field, possible)) = field else {
        let text = handle.try_doc()?.get_selected_text()?;
        return (!text.trim().is_empty()).then_some(TextSpot::Selected(text));
    };
    let edit = move |what: Option<TextEdit>| {
        let mut document = handle.doc_mut();
        if document.get_node(field).is_none() {
            return;
        }
        document.set_focus_to(field);
        if let Some(what) = what {
            document.queue_event(pressed(field, what));
        }
    };
    Some(TextSpot::Field {
        possible,
        edit: Rc::new(edit),
    })
}

/// What can be done with the text of this element, if it is a field.
fn possible(document: &BaseDocument, id: NodeId) -> Option<Vec<TextEdit>> {
    let element = document.get_node(id)?.element_data()?;
    let input = element.text_input_data()?;
    let is_fixed = [local_name!("readonly"), local_name!("disabled")]
        .into_iter()
        .any(|name| element.has_attr(name));
    let (can_undo, can_redo) = input.can_go_back();
    let is_selected = !input.is_secret() && input.editor.selected_text().is_some();
    let all = [
        (TextEdit::Undo, can_undo && !is_fixed),
        (TextEdit::Redo, can_redo && !is_fixed),
        (TextEdit::Cut, is_selected && !is_fixed),
        (TextEdit::Copy, is_selected),
        (TextEdit::Paste, !is_fixed),
        (TextEdit::SelectAll, !input.value().is_empty()),
    ];
    let possible = all.into_iter().filter(|(_, is_possible)| *is_possible);
    Some(possible.map(|(edit, _)| edit).collect())
}

/// The key for it. Whoever listens for that in the field hears of it too.
fn pressed(field: NodeId, edit: TextEdit) -> DomEvent {
    let (letter, code) = match edit {
        TextEdit::Undo | TextEdit::Redo => ("z", Code::KeyZ),
        TextEdit::Cut => ("x", Code::KeyX),
        TextEdit::Copy => ("c", Code::KeyC),
        TextEdit::Paste => ("v", Code::KeyV),
        TextEdit::SelectAll => ("a", Code::KeyA),
    };
    let mut modifiers = if cfg!(target_os = "macos") {
        Modifiers::META
    } else {
        Modifiers::CONTROL
    };
    modifiers.set(Modifiers::SHIFT, edit == TextEdit::Redo);
    let key = BlitzKeyEvent {
        key: Key::Character(letter.into()),
        code,
        modifiers,
        location: Location::Standard,
        is_auto_repeating: false,
        is_composing: false,
        state: KeyState::Pressed,
        text: None,
    };
    DomEvent::new(
        field,
        DomEventData::KeyDown(key),
        EventDispatchSource::UserAgent,
    )
}

/// Whether a field of the page this element is on has the focus.
#[must_use]
pub fn is_writing(element: &MountedData) -> bool {
    element.downcast::<NodeHandle>().is_some_and(|handle| {
        let document = handle.doc_mut();
        document
            .get_focussed_node_id()
            .and_then(|id| document.get_node(id)?.element_data())
            .is_some_and(|element| element.text_input_data().is_some())
    })
}

/// Puts a text into a field, with the caret at this byte of it. What is selected before the
/// caret stays selected if nothing changes.
pub fn write(element: &MountedData, text: &str, caret: usize) {
    if let Some(handle) = element.downcast::<NodeHandle>() {
        let id = handle.node_id();
        handle.doc_mut().with_text_input(id, |mut driver| {
            let end = driver.editor.raw_selection().text_range().end;
            if driver.editor.raw_text() == text && end == caret {
                return;
            }
            driver.editor.set_text(text);
            driver.move_to_byte(caret);
        });
    }
}

/// How many pixels of the screen one of the page is.
#[must_use]
pub fn pixels(element: &MountedData) -> f64 {
    element
        .downcast::<NodeHandle>()
        .map_or(1.0, |handle| f64::from(handle.doc_mut().viewport().scale()))
}

/// Shows everything on the page this element is on so many times as large as usual, but less
/// than that if else fewer than `least_width` pixels of it fit in the window.
pub fn set_scale(element: &MountedData, scale: f32, least_width: f32) {
    let Some(handle) = element.downcast::<NodeHandle>() else {
        return;
    };
    let mut document = handle.doc_mut();
    let viewport = document.viewport();
    #[expect(clippy::cast_precision_loss, reason = "no screen has so many pixels")]
    let width = viewport.window_size.0 as f32 / viewport.hidpi_scale;
    let zoom = zoom(scale, width, least_width);
    if (viewport.zoom() - zoom).abs() > f32::EPSILON {
        document.zoom_to(zoom);
    }
}

/// How many times as large everything is shown in a window this wide.
fn zoom(scale: f32, width: f32, least_width: f32) -> f32 {
    if width <= 0.0 {
        // It has no size yet.
        return scale;
    }
    // A window that is too narrow already is not made smaller for it.
    let most = (width / least_width).max(1.0);
    scale.min(most)
}

/// A file that somebody chose. How large it is turns out when it is prepared.
#[must_use]
pub fn outbound(path: &Path) -> Option<Outbound> {
    Some(Outbound {
        name: path.file_name()?.to_string_lossy().into_owned(),
        size: 0,
        content: Content::File(path.into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_that_is_wide_enough_shows_things_as_large_as_chosen() {
        assert_eq!(zoom(1.5, 1280.0, 768.0), 1.5);
        assert_eq!(zoom(0.5, 1280.0, 768.0), 0.5);
    }

    #[test]
    fn enough_of_the_page_always_fits_into_the_window() {
        assert_eq!(zoom(2.5, 1536.0, 768.0), 2.0);
        assert_eq!(zoom(2.5, 700.0, 768.0), 1.0);
    }
}
