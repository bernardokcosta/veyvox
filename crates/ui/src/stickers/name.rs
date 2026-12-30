use std::rc::Rc;

use dioxus::prelude::*;
use veyvox_domain::stickers::{STICKER_NAME_MAX, sticker_name};

use crate::{host::use_host, layers::focus, texts::Texts};

/// The start of a text that has no more than `most` units, which is how servers and browsers
/// count.
pub(crate) fn cut(text: &str, most: usize) -> &str {
    let mut units = 0;
    let end = text.char_indices().find(|(_, letter)| {
        units += letter.len_utf16();
        units > most
    });
    end.map_or(text, |(at, _)| &text[..at])
}

/// Why a name cannot be stored, before the server says the same.
pub(crate) fn bad_name(name: &str, texts: Texts) -> Option<String> {
    let max: [veyvox_locale::Value<'_>; 1] = [("max", &STICKER_NAME_MAX)];
    match sticker_name(name) {
        Some(_) => None,
        None => Some(texts.fill("errors:sticker_name_invalid", &max)),
    }
}

/// A field that takes no more than `most` units.
#[component]
pub(crate) fn NameField(
    value: String,
    most: usize,
    /// How many lines it shows, if somebody can write more than one.
    #[props(default)]
    rows: Option<u32>,
    /// What it is for. Stands in it as long as it is empty.
    label: String,
    class: String,
    #[props(default)] is_off: bool,
    /// Whether to begin here.
    #[props(default)]
    is_first: bool,
    onchange: Callback<String>,
    /// The enter key was pressed, where there is one line.
    #[props(default)]
    onenter: Callback<()>,
) -> Element {
    let host = use_host();
    let mut field = use_signal(|| None::<Rc<MountedData>>);
    let write = use_callback(move |event: FormEvent| {
        let typed = event.value();
        let text = cut(&typed, most);
        if text.len() < typed.len()
            && let Some(field) = &*field.peek()
        {
            host.write(field, text, text.len());
        }
        onchange.call(text.to_owned());
    });
    let begin = move |event: MountedEvent| {
        field.set(Some(event.data()));
        let begin = is_first.then(|| focus(&event));
        async move {
            if let Some(begin) = begin {
                begin.await;
            }
        }
    };
    if let Some(rows) = rows {
        return rsx! {
            textarea {
                rows: "{rows}",
                class,
                disabled: is_off,
                value: "{value}",
                placeholder: "{label}",
                "aria-label": "{label}",
                oninput: write,
                onmounted: begin,
            }
        };
    }
    rsx! {
        input {
            r#type: "text",
            class,
            disabled: is_off,
            value: "{value}",
            placeholder: "{label}",
            "aria-label": "{label}",
            oninput: write,
            onkeydown: move |event| {
                if event.key() == Key::Named(NamedKey::Enter) && !event.is_composing() {
                    event.prevent_default();
                    onenter.call(());
                }
            },
            onmounted: begin,
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::cut;

    #[rstest]
    #[case::shorter("cat", 5, "cat")]
    #[case::as_long("cat", 3, "cat")]
    #[case::longer("cats", 3, "cat")]
    #[case::whole_letters_only("a👍b", 2, "a")]
    #[case::counted_in_units("a👍b", 3, "a👍")]
    fn a_name_is_cut_where_the_server_would_refuse_it(
        #[case] text: &str,
        #[case] most: usize,
        #[case] expected: &str,
    ) {
        assert_eq!(cut(text, most), expected);
    }
}
