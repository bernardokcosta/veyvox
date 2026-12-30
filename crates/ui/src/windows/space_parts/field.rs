//! Fields for text that keep to how much the server takes.

use std::rc::Rc;

use dioxus::prelude::*;

use crate::{
    host::{Host, use_host},
    layers::focus,
};

/// How long a text is, as the server counts.
pub(crate) fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The beginning of a text, no longer than `most`.
pub(crate) fn shortened(text: &str, most: usize) -> &str {
    let mut left = most;
    let end = text.char_indices().find(|(_, letter)| {
        let length = letter.len_utf16();
        let is_over = length > left;
        left = left.saturating_sub(length);
        is_over
    });
    end.map_or(text, |(end, _)| &text[..end])
}

/// What is kept of what somebody wrote. What the field shows follows it.
fn keep(host: &dyn Host, field: Option<&MountedData>, written: String, most: usize) -> String {
    let kept = shortened(&written, most);
    if kept.len() == written.len() {
        return written;
    }
    if let Some(field) = field {
        host.write(field, kept, kept.len());
    }
    kept.to_owned()
}

/// What a key does in a field, apart from writing.
fn act(event: &KeyboardEvent, onenter: Option<Callback<()>>, onescape: Option<Callback<()>>) {
    if event.is_composing() {
        return;
    }
    let act = match event.key() {
        Key::Named(NamedKey::Enter) => onenter,
        Key::Named(NamedKey::Escape) => onescape,
        _ => return,
    };
    if let Some(act) = act {
        event.prevent_default();
        event.stop_propagation();
        act.call(());
    }
}

/// One line.
#[component]
pub(crate) fn Field(
    text: String,
    name: String,
    #[props(default)] placeholder: String,
    most: usize,
    #[props(default = "input-standard w-full".to_owned())] class: String,
    /// Begins with the focus.
    #[props(default)]
    is_first: bool,
    #[props(default)] is_off: bool,
    onchange: Callback<String>,
    #[props(default)] onenter: Option<Callback<()>>,
    /// Takes the key from whatever is around the field.
    #[props(default)]
    onescape: Option<Callback<()>>,
    #[props(default)] onleave: Option<Callback<()>>,
) -> Element {
    let host = use_host();
    let mut element = use_signal(|| None::<Rc<MountedData>>);
    rsx! {
        input {
            r#type: "text",
            class,
            "aria-label": name,
            value: "{text}",
            placeholder,
            disabled: is_off,
            onmounted: move |event| {
                element.set(Some(event.data()));
                let focus = is_first.then(|| focus(&event));
                async move {
                    if let Some(focus) = focus {
                        focus.await;
                    }
                }
            },
            oninput: move |event| {
                let kept = keep(&*host, element.peek().as_deref(), event.value(), most);
                onchange.call(kept);
            },
            onkeydown: move |event| act(&event, onenter, onescape),
            onblur: move |_| {
                if let Some(onleave) = onleave {
                    onleave.call(());
                }
            },
        }
    }
}

/// Several lines.
#[component]
pub(crate) fn Area(
    text: String,
    name: String,
    #[props(default)] placeholder: String,
    #[props(default = 3)] rows: u32,
    /// Without it, it can become too long, for whoever pasted something to shorten it.
    #[props(default)]
    most: Option<usize>,
    #[props(default = "input-standard w-full resize-none".to_owned())] class: String,
    /// Begins with the focus.
    #[props(default)]
    is_first: bool,
    #[props(default)] is_off: bool,
    onchange: Callback<String>,
    /// With Ctrl and Enter.
    #[props(default)]
    onenter: Option<Callback<()>>,
    #[props(default)] onescape: Option<Callback<()>>,
) -> Element {
    let host = use_host();
    let mut element = use_signal(|| None::<Rc<MountedData>>);
    rsx! {
        textarea {
            class,
            "aria-label": name,
            rows: "{rows}",
            value: "{text}",
            placeholder,
            readonly: is_off,
            onmounted: move |event| {
                element.set(Some(event.data()));
                let focus = is_first.then(|| focus(&event));
                async move {
                    if let Some(focus) = focus {
                        focus.await;
                    }
                }
            },
            oninput: move |event| {
                let most = most.unwrap_or(usize::MAX);
                let kept = keep(&*host, element.peek().as_deref(), event.value(), most);
                onchange.call(kept);
            },
            onkeydown: move |event| {
                let modifiers = event.modifiers();
                let is_meant = modifiers.ctrl() || modifiers.meta();
                act(&event, onenter.filter(|_| is_meant), onescape);
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case("abc", 3, "abc")]
    #[case("abcd", 3, "abc")]
    // Counts as two, and is never cut in half.
    #[case("ab😀", 3, "ab")]
    #[case("ab😀", 4, "ab😀")]
    #[case("", 0, "")]
    fn a_text_ends_before_it_is_too_long(
        #[case] text: &str,
        #[case] most: usize,
        #[case] kept: &str,
    ) {
        assert_eq!(shortened(text, most), kept);
        assert!(length(kept) <= most);
    }
}
