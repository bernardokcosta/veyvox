//! What a group is like and who is in it. Its owner changes that right here.

use dioxus::prelude::*;
use veyvox_domain::ids::ConversationId;

use super::{Header, shapes};
use crate::{
    account::use_view,
    frame::right::group::Roster,
    parts::Drawn,
    people::{Question, use_people},
    texts::use_texts,
    windows::{Group, GroupPicture, MOST_MEMBERS, NAME_MAX, Window, use_group_form, use_saving},
};

#[component]
pub(super) fn GroupScreen(id: ConversationId) -> Element {
    let texts = use_texts();
    let group = use_view(move |world| Group::of(world, id, texts)).flatten();
    rsx! {
        if let Some(group) = group {
            Shown { id, group }
        } else {
            Header { title: texts.get("dm:groupInfo.title") }
            div { class: "flex-1 flex items-center justify-center text-txt-tertiary text-sm",
                {texts.get("dm:groupInfo.notFound")}
            }
        }
    }
}

#[component]
fn Shown(id: ConversationId, group: Group) -> Element {
    let texts = use_texts();
    let people = use_people();
    let mut is_changed = use_signal(|| false);
    let form = use_group_form(id, &group);
    let count = group.members.len();
    let is_full = count >= MOST_MEMBERS;
    let is_open = is_changed() && group.is_mine;
    let stop = use_callback(move |()| {
        form.reset();
        is_changed.set(false);
    });
    let save = use_saving(form, stop);
    let (name, problem, is_busy) = (form.name, form.problem, form.is_busy);
    let title = group.title.clone();
    rsx! {
        Header { title: texts.get("dm:groupInfo.title"),
            if is_open {
                button {
                    r#type: "button",
                    class: "px-2 py-1 touch:min-h-10 text-sm text-txt-tertiary hover:text-txt-secondary",
                    "aria-label": texts.get("dm:groupInfo.cancelEdit"),
                    onclick: move |_| stop.call(()),
                    {texts.get("common:actions.cancel")}
                }
            }
        }
        div { class: "flex-1 min-h-0 overflow-y-auto",
            div { class: "flex flex-col items-center gap-3 px-4 pt-8 pb-6 border-b border-border-soft",
                GroupPicture { group: group.clone(), form, can_change: is_open }
                if is_open {
                    input {
                        r#type: "text",
                        class: "input-standard w-full max-w-[280px] text-center text-base",
                        value: "{name}",
                        placeholder: group.plain,
                        maxlength: "{NAME_MAX}",
                        "aria-label": texts.get("dm:groupSettings.nameAria"),
                        oninput: move |event| form.write(&event.value()),
                    }
                } else {
                    h1 {
                        class: "text-xl font-semibold text-txt-primary text-center truncate max-w-[260px]",
                        title: "{title}",
                        "{title}"
                    }
                }
                p { class: "text-xs text-txt-tertiary",
                    {texts.count("dm:groupInfo.memberCount", count as u64)}
                }
                if group.is_mine && !is_open {
                    button {
                        r#type: "button",
                        class: "mt-1 px-4 py-1.5 touch:min-h-10 rounded-full bg-surface-elevated hover:bg-interactive-hover text-txt-secondary text-xs font-medium transition-colors",
                        onclick: move |_| is_changed.set(true),
                        {texts.get("common:actions.edit")}
                    }
                }
                if let Some(text) = problem().filter(|_| is_open) {
                    div {
                        role: "alert",
                        class: "w-full max-w-[280px] mt-1 p-2 bg-accent-rose/10 border border-accent-rose/30 rounded text-txt-danger text-xs text-center",
                        {text}
                    }
                }
            }
            div { class: "px-4 py-3 border-b border-border-soft",
                button {
                    r#type: "button",
                    class: "w-full flex items-center justify-center gap-2 px-3 py-2.5 touch:min-h-10 rounded-md bg-accent-mint/10 hover:bg-accent-mint/20 text-accent-mint text-sm font-medium transition-colors disabled:opacity-50 disabled:cursor-not-allowed",
                    disabled: is_full,
                    onclick: move |_| people.windows.open(Window::AddToConversation(id)),
                    Drawn { shape: shapes::PLUS, size: 16 }
                    {texts.get("dm:groupSettings.addMember")}
                    if is_full {
                        span { class: "text-[11px] text-txt-tertiary",
                            {texts.get("dm:groupSettings.groupFullSuffix")}
                        }
                    }
                }
            }
            div { class: "p-3", Roster { id } }
            div { class: "px-4 py-4 border-t border-border-soft",
                button {
                    r#type: "button",
                    class: "w-full px-4 py-2.5 touch:min-h-10 text-accent-rose hover:bg-accent-rose/10 text-sm font-medium rounded-md transition-colors",
                    onclick: move |_| people.ask(Question::LeaveGroup(id)),
                    {texts.get("dm:leave.title")}
                }
            }
        }
        if is_open {
            // The whole app ends where the keyboard begins, so this stays above it.
            div {
                class: "flex-shrink-0 bg-surface-base border-t border-border-hard px-4 pt-3 flex items-center justify-end gap-2",
                style: "padding-bottom:calc(12px + var(--safe-bottom))",
                button {
                    r#type: "button",
                    disabled: is_busy(),
                    class: "px-3 py-1.5 touch:min-h-10 text-sm text-txt-tertiary hover:text-txt-secondary transition-colors disabled:opacity-50",
                    onclick: move |_| stop.call(()),
                    {texts.get("common:actions.cancel")}
                }
                button {
                    r#type: "button",
                    disabled: !form.is_changed() || is_busy(),
                    class: "px-4 py-1.5 touch:min-h-10 bg-accent-primary hover:bg-accent-primary/80 text-white text-sm font-medium rounded-full transition-colors disabled:opacity-50 disabled:cursor-not-allowed",
                    onclick: move |_| save.call(()),
                    {texts.get(if is_busy() { "common:states.saving" } else { "common:actions.save" })}
                }
            }
        }
    }
}
