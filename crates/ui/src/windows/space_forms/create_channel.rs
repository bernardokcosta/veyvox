use dioxus::prelude::*;
use veyvox_domain::ids::{CategoryId, SpaceId};
use veyvox_protocol::channels::CreateChannel as NewChannel;

use super::{NAME_MOST, TOPIC_MOST, normal_topic};
use crate::{
    account::{use_api, use_view},
    layers::Dialog,
    parts::{
        Icon, Select,
        shapes::{CHANNEL, VOICE},
    },
    texts::use_texts,
    windows::{
        space_parts::{Actions, Failed, Field, Label},
        use_windows,
    },
};

/// Makes a channel, in this category to begin with.
#[component]
pub(in super::super) fn CreateChannel(
    space: SpaceId,
    #[props(!optional)] category: Option<CategoryId>,
) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let api = use_api();
    let mut is_voice = use_signal(|| false);
    let mut name = use_signal(String::new);
    let mut topic = use_signal(String::new);
    let mut chosen = use_signal(|| category);
    let mut problem = use_signal(|| None::<String>);
    let mut is_busy = use_signal(|| false);
    let categories = use_view(move |world| {
        let sections = world.space(space)?.sections().into_iter();
        let categories = sections.filter_map(|section| section.category);
        let named = categories.map(|category| (Some(category.id), category.name.clone()));
        Some(named.collect::<Vec<_>>())
    });
    let categories = categories.flatten().unwrap_or_default();
    // It can be deleted meanwhile.
    let within = chosen().filter(|id| categories.iter().any(|(known, _)| *known == Some(*id)));

    let submit = use_callback(move |()| {
        let Some(api) = api.peek().clone().filter(|_| !is_busy()) else {
            return;
        };
        let written = name.peek().trim().to_owned();
        if written.is_empty() {
            problem.set(Some(texts.get("spaces:channel.create.nameRequired")));
            return;
        }
        let kind = if is_voice() { "voice" } else { "text" };
        let channel = NewChannel {
            name: written,
            kind: Some(kind.to_owned()),
            topic: normal_topic(&topic.peek()),
            category_id: within,
        };
        problem.set(None);
        is_busy.set(true);
        spawn(async move {
            match api.create_channel(space, &channel).await {
                // Everybody in the space is told, and so is this.
                Ok(_) => windows.close(),
                Err(failure) => problem.set(Some(texts.failure(&failure))),
            }
            is_busy.set(false);
        });
    });
    let close = move |()| windows.close();
    let kinds = [(false, "text", CHANNEL), (true, "voice", VOICE)];
    let mut choices = vec![(None, texts.get("spaces:channel.create.noCategory"))];
    choices.extend(categories);
    rsx! {
        Dialog { title: texts.get("spaces:channel.create.title"), onclose: close,
            if let Some(problem) = problem() {
                div { class: "mb-3", Failed { text: problem } }
            }
            div { class: "mb-4",
                Label { text: texts.get("spaces:channel.create.typeLabel") }
                div { class: "space-y-2",
                    for (own , kind , shape) in kinds {
                        button {
                            key: "{kind}",
                            r#type: "button",
                            role: "radio",
                            "aria-checked": "{is_voice() == own}",
                            class: "w-full text-left flex items-center gap-3 p-3 rounded cursor-pointer border",
                            class: if is_voice() == own { "border-accent-primary bg-interactive-hover" } else { "border-border-soft bg-surface-channel hover:bg-interactive-hover" },
                            onclick: move |_| is_voice.set(own),
                            Icon { shape, size: 20, class: "text-txt-tertiary flex-shrink-0" }
                            div {
                                div { class: "text-sm font-medium text-txt-primary",
                                    {texts.get(&format!("spaces:channel.create.types.{kind}.name"))}
                                }
                                div { class: "text-xs text-txt-tertiary",
                                    {texts.get(&format!("spaces:channel.create.types.{kind}.description"))}
                                }
                            }
                        }
                    }
                }
            }
            div { class: "mb-4",
                Label { text: texts.get("spaces:channel.create.nameLabel") }
                Field {
                    text: name(),
                    name: texts.get("spaces:channel.create.nameLabel"),
                    placeholder: texts.get("spaces:channel.create.namePlaceholder"),
                    most: NAME_MOST,
                    is_first: true,
                    onchange: move |text| name.set(text),
                    onenter: submit,
                }
            }
            if !is_voice() {
                div { class: "mb-4",
                    Label { text: texts.get("spaces:channel.create.topicLabel") }
                    Field {
                        text: topic(),
                        name: texts.get("spaces:channel.create.topicLabel"),
                        placeholder: texts.get("spaces:channel.create.topicPlaceholder"),
                        most: TOPIC_MOST,
                        onchange: move |text| topic.set(text),
                        onenter: submit,
                    }
                }
            }
            if choices.len() > 1 {
                div { class: "mb-4",
                    Label { text: texts.get("spaces:channel.create.categoryLabel") }
                    Select {
                        value: within,
                        choices,
                        name: texts.get("spaces:channel.create.categoryLabel"),
                        onchange: move |id| chosen.set(id),
                    }
                }
            }
            Actions {
                submit: if is_busy() { texts.get("spaces:channel.create.submitting") } else { texts.get("spaces:channel.create.submit") },
                is_off: is_busy(),
                onsubmit: submit,
                oncancel: close,
            }
        }
    }
}
