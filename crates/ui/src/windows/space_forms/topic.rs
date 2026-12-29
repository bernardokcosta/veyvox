//! What a channel is about.

use dioxus::prelude::*;

use crate::{
    texts::use_texts,
    windows::space_parts::{Area, Label, Reply, length},
};

/// How long a topic can be.
pub(super) const TOPIC_MOST: usize = 1024;

/// A topic as the server keeps it. One without anything in it is none.
pub(super) fn normal_topic(written: &str) -> Option<String> {
    let topic = written.replace("\r\n", "\n").replace('\r', "\n");
    let topic = topic.trim();
    (!topic.is_empty()).then(|| topic.to_owned())
}

/// Shows the topic, and lets those change it who may. What is written stays when somebody
/// else changes the topic meanwhile, or when it cannot be saved.
#[component]
pub(super) fn Topic(
    #[props(!optional)] topic: Option<String>,
    can_edit: bool,
    onsave: Callback<(Option<String>, Reply)>,
) -> Element {
    let texts = use_texts();
    // `None`: as it is saved.
    let mut draft = use_signal(|| None::<String>);
    let mut is_busy = use_signal(|| false);
    let written = draft().map(|draft| normal_topic(&draft));
    let next = written.unwrap_or_else(|| topic.clone());
    let is_changed = next != topic;
    let used = length(next.as_deref().unwrap_or_default());
    let is_too_long = used > TOPIC_MOST;
    let discard = use_callback(move |()| {
        if !is_busy() {
            draft.set(None);
        }
    });
    let save = use_callback(move |()| {
        if is_busy() || !is_changed || is_too_long {
            return;
        }
        is_busy.set(true);
        let done = Callback::new(move |answer: Result<(), _>| {
            is_busy.set(false);
            if answer.is_ok() {
                draft.set(None);
            }
        });
        onsave.call((next.clone(), done));
    });
    let label = texts.get("spaces:channel.settings.topic.label");
    if !can_edit {
        return rsx! {
            div {
                Label { text: label }
                if let Some(topic) = topic {
                    p { class: "text-sm text-txt-secondary whitespace-pre-wrap break-words", {topic} }
                } else {
                    p { class: "text-sm text-txt-tertiary", {texts.get("spaces:channel.settings.topic.empty")} }
                }
            }
        };
    }
    let counter = [
        ("used", &used as &dyn std::fmt::Display),
        ("max", &TOPIC_MOST),
    ];
    rsx! {
        div {
            Label { text: label.clone() }
            Area {
                text: draft().or_else(|| topic.clone()).unwrap_or_default(),
                name: label,
                placeholder: texts.get("spaces:channel.settings.topic.placeholder"),
                class: "input-standard w-full resize-y min-h-[4.5rem] max-h-64 scrollbar-thin",
                is_off: is_busy(),
                onchange: move |text| draft.set(Some(text).filter(|text| Some(text) != topic.as_ref())),
                onenter: save,
                onescape: is_changed.then_some(discard),
            }
            div { class: "mt-1 flex items-start justify-between gap-3",
                p { class: "text-xs text-txt-tertiary", {texts.get("spaces:channel.settings.topic.hint")} }
                span {
                    class: "flex-shrink-0 text-[11px] tabular-nums",
                    class: if is_too_long { "text-txt-danger" } else { "text-txt-tertiary" },
                    {texts.fill("spaces:channel.settings.topic.counter", &counter)}
                }
            }
            if is_too_long {
                p { role: "alert", class: "mt-1 text-xs text-txt-danger",
                    {texts.fill("spaces:channel.settings.topic.tooLong", &counter[1..])}
                }
            }
            if is_changed {
                div { class: "mt-2 flex justify-end gap-2",
                    button {
                        r#type: "button",
                        class: "px-2.5 py-1.5 text-sm text-txt-tertiary hover:text-txt-secondary transition-colors disabled:opacity-50 touch:min-h-10",
                        disabled: is_busy(),
                        onclick: move |_| discard.call(()),
                        {texts.get("spaces:channel.settings.topic.reset")}
                    }
                    button {
                        r#type: "button",
                        class: "px-3 py-1.5 bg-accent-primary hover:bg-accent-primary/80 text-white text-sm font-medium rounded transition-colors disabled:opacity-50 touch:min-h-10",
                        disabled: is_busy() || is_too_long,
                        onclick: move |_| save.call(()),
                        if is_busy() {
                            {texts.get("common:states.saving")}
                        } else {
                            {texts.get("common:actions.save")}
                        }
                    }
                }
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
}
