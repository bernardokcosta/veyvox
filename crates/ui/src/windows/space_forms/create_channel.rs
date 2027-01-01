use dioxus::prelude::*;
use veyvox_domain::ids::{CategoryId, SpaceId};
use veyvox_protocol::channels::CreateChannel as NewChannel;

use super::{NAME_MOST, TOPIC_MOST, add_channel::HASH, normal_topic};
use crate::{
    account::{use_api, use_view},
    parts::Select,
    pocket::shapes::SPEAKER,
    texts::use_texts,
    windows::{
        space_parts::{Choosable, Failed, Field, Pane, SmallTitle, Tiles},
        use_windows,
    },
};

/// Makes a channel, in this category to begin with.
#[component]
pub(super) fn CreateChannel(
    space: SpaceId,
    #[props(!optional)] category: Option<CategoryId>,
    is_shown: bool,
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
            topic: normal_topic(&topic.peek()).filter(|_| !is_voice()),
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
    let kinds = [(false, "text", HASH), (true, "voice", SPEAKER)];
    let kinds = kinds.map(|(id, kind, shape)| Choosable {
        id,
        label: texts.get(&format!("spaces:channel.create.types.{kind}.name")),
        shape,
        hint: texts.get(&format!("spaces:channel.create.types.{kind}.description")),
    });
    let mut choices = vec![(None, texts.get("spaces:channel.create.noCategory"))];
    choices.extend(categories);
    rsx! {
        Pane {
            is_shown,
            buttons: rsx! {
                button {
                    r#type: "button",
                    class: "btn btn-quiet",
                    onclick: move |_| windows.close(),
                    {texts.get("common:actions.cancel")}
                }
                button {
                    r#type: "button",
                    class: "btn btn-primary",
                    disabled: is_busy(),
                    onclick: move |_| submit.call(()),
                    if is_busy() {
                        {texts.get("spaces:channel.create.submitting")}
                    } else {
                        {texts.get("spaces:channel.create.submit")}
                    }
                }
            },
            if let Some(problem) = problem() {
                Failed { text: problem }
            }
            Tiles {
                title: texts.get("spaces:channel.create.typeLabel"),
                choices: kinds.to_vec(),
                chosen: is_voice(),
                onchoose: move |own| is_voice.set(own),
            }
            div {
                SmallTitle { text: texts.get("spaces:channel.create.nameLabel") }
                // It comes anew with its form, and so takes the focus each time.
                if is_shown {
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
            }
            if choices.len() > 1 {
                div {
                    SmallTitle { text: texts.get("spaces:channel.create.categoryLabel") }
                    Select {
                        value: within,
                        choices,
                        name: texts.get("spaces:channel.create.categoryLabel"),
                        onchange: move |id| chosen.set(id),
                    }
                }
            }
            if !is_voice() {
                div {
                    SmallTitle { text: texts.get("spaces:channel.create.topicLabel") }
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
        }
    }
}
