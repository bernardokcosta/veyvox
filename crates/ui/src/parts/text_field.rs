use std::rc::Rc;

use dioxus::prelude::*;

use crate::host::use_host;

/// A field that takes no more text than there is room for. The renderer knows no
/// `maxlength`.
#[component]
pub(crate) fn TextField(
    text: String,
    /// In UTF-16 units, as the server counts.
    most: usize,
    name: String,
    #[props(default)] placeholder: String,
    /// How many lines it is high, if it takes more than one.
    #[props(default, into)]
    rows: Option<u8>,
    #[props(default)] is_off_limits: bool,
    #[props(default = "input-standard w-full".to_owned())] class: String,
    onchange: Callback<String>,
    #[props(default)] onkeydown: Option<Callback<KeyboardEvent>>,
) -> Element {
    let host = use_host();
    let mut field = use_signal(|| None::<Rc<MountedData>>);
    let input = move |event: FormEvent| {
        let mut text = event.value();
        let room = fitting(&text, most);
        if room < text.len() {
            text.truncate(room);
            if let Some(field) = &*field.peek() {
                let caret = host.field(field).map_or(room, |field| field.selection.end);
                host.write(field, &text, text.floor_char_boundary(caret));
            }
        }
        onchange.call(text);
    };
    let keys = move |event: KeyboardEvent| {
        if let Some(onkeydown) = onkeydown {
            onkeydown.call(event);
        }
    };
    match rows {
        Some(rows) => rsx! {
            textarea {
                class,
                rows: "{rows}",
                "aria-label": name,
                value: text,
                placeholder,
                disabled: is_off_limits,
                onmounted: move |event| field.set(Some(event.data())),
                oninput: input,
                onkeydown: keys,
            }
        },
        None => rsx! {
            input {
                r#type: "text",
                class,
                "aria-label": name,
                value: text,
                placeholder,
                disabled: is_off_limits,
                onmounted: move |event| field.set(Some(event.data())),
                oninput: input,
                onkeydown: keys,
            }
        },
    }
}

/// How many bytes of a text are left when it has no more than `most` UTF-16 units.
fn fitting(text: &str, most: usize) -> usize {
    let mut units = 0;
    text.char_indices()
        .find(|(_, letter)| {
            units += letter.len_utf16();
            units > most
        })
        .map_or(text.len(), |(at, _)| at)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case("abc", 3, "abc")]
    #[case("abcd", 3, "abc")]
    #[case("ééé", 2, "éé")]
    #[case("ab\u{1f600}", 3, "ab")]
    #[case("ab\u{1f600}", 4, "ab\u{1f600}")]
    #[case("", 0, "")]
    fn a_text_ends_where_there_is_no_more_room(
        #[case] text: &str,
        #[case] most: usize,
        #[case] fits: &str,
    ) {
        assert_eq!(&text[..fitting(text, most)], fits);
    }
}
