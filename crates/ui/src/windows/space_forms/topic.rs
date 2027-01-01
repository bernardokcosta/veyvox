//! What a channel is about.

use dioxus::prelude::*;

use crate::{
    texts::use_texts,
    windows::space_parts::{Area, SmallTitle, length},
};

/// How long a topic can be.
pub(super) const TOPIC_MOST: usize = 1024;

/// A topic as the server keeps it. One without anything in it is none.
pub(super) fn normal_topic(written: &str) -> Option<String> {
    let topic = written.replace("\r\n", "\n").replace('\r', "\n");
    let topic = topic.trim();
    (!topic.is_empty()).then(|| topic.to_owned())
}

/// Whether the server would refuse it.
pub(super) fn is_too_long(written: &str) -> bool {
    used(written) > TOPIC_MOST
}

fn used(written: &str) -> usize {
    length(&normal_topic(written).unwrap_or_default())
}

/// Shows the topic, and lets those change it who may.
#[component]
pub(super) fn Topic(
    text: String,
    can_edit: bool,
    is_off: bool,
    onchange: Callback<String>,
    /// With Ctrl and Enter.
    onenter: Callback<()>,
) -> Element {
    let texts = use_texts();
    let label = texts.get("spaces:channel.settings.topic.label");
    if !can_edit {
        return rsx! {
            div {
                SmallTitle { text: label }
                if text.is_empty() {
                    p { class: "text-sm text-txt-tertiary", {texts.get("spaces:channel.settings.topic.empty")} }
                } else {
                    p { class: "text-sm text-txt-secondary whitespace-pre-wrap break-words", {text} }
                }
            }
        };
    }
    let is_too_long = is_too_long(&text);
    let used = used(&text);
    let counter = [
        ("used", &used as &dyn std::fmt::Display),
        ("max", &TOPIC_MOST),
    ];
    rsx! {
        div {
            div { class: "flex items-baseline justify-between gap-2",
                SmallTitle { text: label.clone() }
                span {
                    class: "text-[11px] tabular-nums",
                    class: if is_too_long { "text-txt-danger" } else { "text-txt-tertiary" },
                    {texts.fill("spaces:channel.settings.topic.counter", &counter)}
                }
            }
            Area {
                text,
                name: label,
                placeholder: texts.get("spaces:channel.settings.topic.placeholder"),
                is_off,
                onchange,
                onenter,
            }
            if is_too_long {
                p { role: "alert", class: "mt-1.5 text-xs text-txt-danger",
                    {texts.fill("spaces:channel.settings.topic.tooLong", &counter[1..])}
                }
            } else {
                p { class: "mt-1.5 text-xs text-txt-tertiary", {texts.get("spaces:channel.settings.topic.hint")} }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case("", None)]
    #[case(" \r\n ", None)]
    #[case(" one\r\ntwo\rthree ", Some("one\ntwo\nthree"))]
    fn a_topic_is_kept_as_the_server_keeps_it(#[case] written: &str, #[case] topic: Option<&str>) {
        assert_eq!(normal_topic(written).as_deref(), topic);
    }

    #[test]
    fn space_around_a_topic_does_not_make_it_too_long() {
        let longest = "a".repeat(TOPIC_MOST);
        assert!(!is_too_long(&format!("  {longest}\n")));
        assert!(is_too_long(&format!("{longest}a")));
    }
}
