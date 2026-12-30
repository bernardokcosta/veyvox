//! Text fields. A browser counts letters in UTF-16, and the interface in bytes.

use veyvox_ui::Field;
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{Element, HtmlElement, HtmlInputElement, HtmlTextAreaElement, Window};

use crate::text::{bytes_before, units_before};

/// What decides how wide letters are, and where a line ends.
const LOOK: [&str; 14] = [
    "border-left-width",
    "border-right-width",
    "box-sizing",
    "direction",
    "font",
    "letter-spacing",
    "padding-left",
    "padding-right",
    "tab-size",
    "text-align",
    "text-indent",
    "width",
    "word-break",
    "word-spacing",
];

/// Whether somebody can write in it.
pub(super) fn is_one(element: &Element) -> bool {
    if let Some(input) = element.dyn_ref::<HtmlInputElement>() {
        return !["button", "checkbox", "file", "radio", "range"].contains(&input.type_().as_str());
    }
    element.is_instance_of::<HtmlTextAreaElement>()
        || element
            .dyn_ref::<HtmlElement>()
            .is_some_and(HtmlElement::is_content_editable)
}

pub(super) fn state(window: &Window, element: &Element) -> Option<Field> {
    let (text, start, end) = if let Some(field) = element.dyn_ref::<HtmlTextAreaElement>() {
        let selection = (field.selection_start(), field.selection_end());
        (field.value(), selection.0, selection.1)
    } else {
        let field = element.dyn_ref::<HtmlInputElement>()?;
        let selection = (field.selection_start(), field.selection_end());
        (field.value(), selection.0, selection.1)
    };
    let (start, end) = (start.ok()??, end.ok()??);
    let selection = bytes_before(&text, start)..bytes_before(&text, end);
    #[expect(clippy::cast_precision_loss, reason = "no field is that high")]
    let scroll = element.scroll_top() as f32;
    let before = &text[..selection.end];
    Some(Field {
        caret_x: caret_x(window, element, before).unwrap_or(0.0),
        selection,
        scroll,
    })
}

/// How far the end of a text would be from the left edge of a field. Only a copy of the
/// field can tell: the browser does not say it.
fn caret_x(window: &Window, field: &Element, before: &str) -> Result<f32, JsValue> {
    let document = window.document().ok_or(JsValue::NULL)?;
    let look = window.get_computed_style(field)?.ok_or(JsValue::NULL)?;
    let copy: HtmlElement = document.create_element("div")?.unchecked_into();
    let style = copy.style();
    for name in LOOK {
        style.set_property(name, &look.get_property_value(name)?)?;
    }
    style.set_property("position", "absolute")?;
    style.set_property("visibility", "hidden")?;
    style.set_property("white-space", "pre-wrap")?;
    style.set_property("overflow-wrap", "break-word")?;
    copy.set_text_content(Some(before));
    let caret: HtmlElement = document.create_element("span")?.unchecked_into();
    // Something has to be there for it to be in the line.
    caret.set_text_content(Some("\u{200b}"));
    copy.append_child(&caret)?;
    document.body().ok_or(JsValue::NULL)?.append_child(&copy)?;
    let left = caret.offset_left();
    copy.remove();
    #[expect(clippy::cast_precision_loss, reason = "no field is that wide")]
    Ok(left as f32)
}

/// What is selected before the caret stays selected if nothing changes.
pub(super) fn write(element: &Element, text: &str, caret: usize) {
    let caret = units_before(text, caret);
    let is_there = |value: String, end: Result<Option<u32>, JsValue>| {
        value == text && end.is_ok_and(|end| end == Some(caret))
    };
    let done = if let Some(field) = element.dyn_ref::<HtmlTextAreaElement>() {
        if is_there(field.value(), field.selection_end()) {
            return;
        }
        field.set_value(text);
        field.set_selection_range(caret, caret)
    } else if let Some(field) = element.dyn_ref::<HtmlInputElement>() {
        if is_there(field.value(), field.selection_end()) {
            return;
        }
        field.set_value(text);
        field.set_selection_range(caret, caret)
    } else {
        Ok(())
    };
    if done.is_err() {
        tracing::debug!("this field has no caret");
    }
}
