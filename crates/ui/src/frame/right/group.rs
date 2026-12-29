use dioxus::prelude::*;
use veyvox_domain::ids::{ConversationId, UserId};

use super::{Column, HEADING};
use crate::{
    account::use_view,
    people::{GroupMember, GroupRoster},
    texts::use_texts,
};

/// Who is in a group.
#[component]
pub(super) fn Group(id: ConversationId) -> Element {
    let texts = use_texts();
    let count = use_view(move |world| GroupRoster::of(world, id).map(|roster| roster.len()));
    let Some(count) = count.flatten() else {
        return rsx! {};
    };
    let label = texts.get("common:labels.members");
    rsx! {
        Column {
            name: texts.get("dm:roster.resizeHandle"),
            background: "bg-surface-members",
            div { class: "p-3",
                h3 { class: "text-[10.5px] font-bold text-txt-tertiary uppercase tracking-[0.06em] px-2 mb-2",
                    {texts.fill("dm:roster.sectionCount", &[("label", &label), ("total", &count)])}
                }
                Roster { id }
            }
        }
    }
}

/// The people of a group: its owner, who is there, and who is not.
#[component]
pub(crate) fn Roster(id: ConversationId) -> Element {
    let texts = use_texts();
    let roster = use_view(move |world| GroupRoster::of(world, id));
    let Some(roster) = roster.flatten() else {
        return rsx! {};
    };
    let count = |label: &str, total: usize| {
        let label = texts.get(label);
        texts.fill(
            "dm:roster.sectionCount",
            &[("label", &label), ("total", &total)],
        )
    };
    rsx! {
        if let Some(owner) = roster.owner {
            Part { id, title: texts.get("dm:roster.owner"), members: vec![owner], class: "mb-4" }
        }
        if !roster.online.is_empty() {
            Part {
                id,
                title: count("common:states.online", roster.online.len()),
                members: roster.online,
                class: "mb-4",
            }
        }
        if !roster.offline.is_empty() {
            Part {
                id,
                title: count("common:states.offline", roster.offline.len()),
                members: roster.offline,
                class: "opacity-faint",
            }
        }
    }
}

#[component]
fn Part(id: ConversationId, title: String, members: Vec<UserId>, class: &'static str) -> Element {
    rsx! {
        div { class,
            h4 { class: HEADING, {title} }
            for user in members {
                GroupMember { key: "{user}", group: id, user }
            }
        }
    }
}
