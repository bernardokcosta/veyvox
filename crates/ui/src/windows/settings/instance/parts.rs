//! What the pages about the server are made of.

use std::time::Duration;

use dioxus::prelude::*;
use veyvox_client::{api::Failure, time::sleep};
use veyvox_locale::Piece;

use crate::{host::use_host, texts::use_texts};

/// How long a button says that something was copied.
const COPIED_FOR: Duration = Duration::from_secs(2);

/// A small button beside what it is about.
pub(super) const SMALL: &str = "shrink-0 px-3 py-2 text-xs font-medium rounded-lg text-txt-secondary hover:text-txt-primary bg-tint/[0.04] hover:bg-tint/[0.08] transition-colors touch:min-h-10";
/// The box around settings that belong together.
pub(super) const BOX: &str = "card p-4";

/// A button that is not the main thing.
pub(super) const QUIET: &str = "px-3 py-1.5 text-sm text-txt-secondary hover:text-txt-primary bg-tint/[0.04] hover:bg-tint/[0.08] rounded-lg transition-colors disabled:opacity-50 touch:min-h-10";

/// What a page is about.
#[component]
pub(super) fn Heading(title: String, hint: String) -> Element {
    rsx! {
        h2 { class: "text-lg font-semibold text-txt-primary", {title} }
        div { class: "text-xs text-txt-tertiary", {hint} }
    }
}

/// The name of a part of a page.
#[component]
pub(super) fn Label(text: String) -> Element {
    rsx! {
        div { class: "text-[11px] font-semibold text-txt-tertiary uppercase tracking-wider mb-1.5",
            {text}
        }
    }
}

/// Why something was not done.
#[component]
pub(super) fn Wrong(text: String) -> Element {
    rsx! {
        div {
            role: "alert",
            class: "p-2 bg-accent-rose/10 border border-accent-rose/30 rounded text-txt-danger text-sm",
            {text}
        }
    }
}

/// Something a page needs is not there yet, or could not be had.
#[component]
pub(super) fn NotYet(
    waiting: String,
    #[props(!optional)] failure: Option<Failure>,
    onretry: Callback<()>,
) -> Element {
    let texts = use_texts();
    let Some(failure) = failure else {
        return rsx! {
            div { class: "text-sm text-txt-tertiary", {waiting} }
        };
    };
    rsx! {
        div { class: "space-y-3",
            Wrong { text: texts.failure(&failure) }
            button {
                r#type: "button",
                class: "text-sm text-accent-primary hover:underline",
                onclick: move |_| onretry.call(()),
                {texts.get("common:actions.retry")}
            }
        }
    }
}

/// A sentence with names of files and commands, or with something that matters.
#[component]
pub(super) fn Words(
    pieces: Vec<Piece>,
    #[props(default = "font-mono".to_owned())] code: String,
) -> Element {
    rsx! {
        for (index , piece) in pieces.into_iter().enumerate() {
            Fragment { key: "{index}",
                match piece {
                    Piece::Text(text) => rsx! {
                        {text}
                    },
                    Piece::Tagged(tag, text) if tag == "code" => rsx! {
                        code { class: "{code}", {text} }
                    },
                    Piece::Tagged(_, text) => rsx! {
                        strong { {text} }
                    },
                    Piece::Break => rsx! {
                        br {}
                    },
                }
            }
        }
    }
}

/// Copies something, and says so for a moment.
#[component]
pub(super) fn CopyButton(
    #[props(into)] text: String,
    /// What it copies, if that is not beside it.
    #[props(default)]
    label: Option<String>,
) -> Element {
    let texts = use_texts();
    let host = use_host();
    let mut copies = use_signal(|| 0_u32);
    let mut is_copied = use_signal(|| false);
    let name = if is_copied() {
        texts.get("common:actions.copied")
    } else {
        label.unwrap_or_else(|| texts.get("common:actions.copy"))
    };
    rsx! {
        button {
            r#type: "button",
            class: SMALL,
            onclick: move |_| {
                host.copy(text.clone());
                let copy = copies() + 1;
                copies.set(copy);
                is_copied.set(true);
                spawn(async move {
                    sleep(COPIED_FOR).await;
                    if copies() == copy {
                        is_copied.set(false);
                    }
                });
            },
            {name}
        }
    }
}

/// What a button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Look {
    Quiet,
    Main,
    /// It deletes.
    Danger,
}

impl Look {
    const fn class(self) -> &'static str {
        match self {
            Self::Quiet => "bg-tint/[0.06] hover:bg-tint/[0.1] text-txt-secondary",
            Self::Main => "bg-accent-primary hover:bg-accent-primary/80 text-white",
            Self::Danger => "bg-accent-rose hover:bg-accent-rose/80 text-white",
        }
    }
}

#[component]
pub(super) fn ActButton(
    look: Look,
    text: String,
    #[props(default)] is_off_limits: bool,
    #[props(default)] class: String,
    onclick: Callback<()>,
) -> Element {
    rsx! {
        button {
            r#type: "button",
            class: "px-3 py-1.5 {look.class()} text-sm font-medium rounded-lg transition-colors disabled:opacity-50 {class} touch:min-h-10",
            disabled: is_off_limits,
            onclick: move |_| onclick.call(()),
            {text}
        }
    }
}

/// A field for one line.
#[component]
pub(super) fn Line(
    value: String,
    name: String,
    #[props(default)] placeholder: String,
    #[props(default)] is_secret: bool,
    /// How long it can be, as the server counts.
    #[props(default)]
    most: Option<usize>,
    #[props(default)] is_wrong: bool,
    #[props(default)] is_off_limits: bool,
    #[props(default = "input-standard w-full".to_owned())] class: String,
    onchange: Callback<String>,
    /// Whether to begin here.
    #[props(default)]
    is_first: bool,
    /// The enter key was pressed.
    #[props(default)]
    onenter: Option<Callback<()>>,
    /// Somebody went on to something else.
    #[props(default)]
    onleave: Option<Callback<()>>,
) -> Element {
    rsx! {
        input {
            class: "{class}",
            r#type: if is_secret { "password" } else { "text" },
            "aria-label": name,
            "aria-invalid": "{is_wrong}",
            disabled: is_off_limits,
            value,
            placeholder,
            oninput: move |event| {
                let text = event.value();
                onchange.call(most.map_or_else(|| text.clone(), |most| cut(&text, most)));
            },
            onkeydown: move |event| {
                if event.key() == Key::Named(NamedKey::Enter) && !event.is_composing()
                    && let Some(onenter) = onenter
                {
                    event.prevent_default();
                    onenter.call(());
                }
            },
            onmounted: move |event| async move {
                if is_first && let Err(error) = event.set_focus(true).await {
                    tracing::debug!(%error, "cannot begin in a field");
                }
            },
            onblur: move |_| {
                if let Some(onleave) = onleave {
                    onleave.call(());
                }
            },
        }
    }
}

/// A field for a whole number. Only one between `least` and `most` counts; anything else
/// goes away with the focus.
#[component]
pub(super) fn NumberLine(
    value: i64,
    least: i64,
    most: i64,
    name: String,
    class: String,
    onchange: Callback<i64>,
) -> Element {
    let mut typed = use_signal(|| value.to_string());
    let read = move |text: &str| whole(text).map(i64::from);
    use_effect(use_reactive!(|value| {
        if read(&typed.peek()) != Some(value) {
            typed.set(value.to_string());
        }
    }));
    let is_wrong = read(&typed.read()) != Some(value);
    rsx! {
        Line {
            value: typed(),
            name,
            is_wrong,
            class,
            onchange: move |text: String| {
                let next = read(&text);
                typed.set(text);
                if let Some(next) = next.filter(|next| (least..=most).contains(next)) {
                    onchange.call(next);
                }
            },
            onleave: move |()| typed.set(value.to_string()),
        }
    }
}

/// How long a text is for the server, which counts like JavaScript.
pub(super) fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// As much of a text as fits.
fn cut(text: &str, most: usize) -> String {
    let mut room = most;
    text.chars()
        .take_while(|letter| match room.checked_sub(letter.len_utf16()) {
            Some(rest) => {
                room = rest;
                true
            }
            None => false,
        })
        .collect()
}

/// A whole number, as somebody typed it.
pub(super) fn whole(text: &str) -> Option<u32> {
    text.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case("Garden", 6, "Garden")]
    #[case("Garden", 3, "Gar")]
    #[case::half_a_letter_does_not_stay("a😀b", 2, "a")]
    #[case::nothing_jumps_ahead("a😀b", 3, "a😀")]
    fn a_text_is_cut_where_the_server_would_refuse_it(
        #[case] text: &str,
        #[case] most: usize,
        #[case] expected: &str,
    ) {
        assert_eq!(cut(text, most), expected);
        assert!(length(&cut(text, most)) <= most);
    }

    #[rstest]
    #[case(" 90 ", Some(90))]
    #[case("0", Some(0))]
    #[case("1.5", None)]
    #[case("-1", None)]
    #[case("", None)]
    fn only_whole_numbers_are_one(#[case] text: &str, #[case] expected: Option<u32>) {
        assert_eq!(whole(text), expected);
    }
}
