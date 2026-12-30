use dioxus::prelude::*;
use veyvox_domain::ids::{ConversationId, UserId};

use super::{
    GroupTab, MOST_MEMBERS,
    group_form::{Group, GroupForm, GroupPicture, NAME_MAX, use_group_form, use_saving},
};
use crate::{
    account::use_view,
    parts::{AvatarStack, Drawn, Problem},
    people::{GroupMember, Question, use_people},
    texts::use_texts,
    windows::{SettingsFrame, Tab, Tabs, Window},
};

const TITLE: &str = "text-lg font-semibold text-txt-primary";
const LABEL: &str = "text-[11px] font-semibold uppercase tracking-wider mb-1.5";
const CAMERA: &str = "M3 9a2 2 0 012-2h.93a2 2 0 001.664-.89l.812-1.22A2 2 0 0110.07 4h3.86a2 2 0 011.664.89l.812 1.22A2 2 0 0018.07 7H19a2 2 0 012 2v9a2 2 0 01-2 2H5a2 2 0 01-2-2V9zM15 13a3 3 0 11-6 0 3 3 0 016 0z";
const PLUS: &str = "M12 5v14M5 12h14";

/// The settings of a group.
#[component]
pub(in super::super) fn GroupSettings(id: ConversationId, first: GroupTab) -> Element {
    let texts = use_texts();
    let people = use_people();
    let open = use_signal(|| first);
    let group = use_view(move |world| Group::of(world, id, texts)).flatten();
    let is_there = group.is_some();
    use_effect(use_reactive!(|is_there| {
        // One left it, or was removed.
        if !is_there {
            people.windows.close();
        }
    }));
    let Some(group) = group else {
        return rsx! {};
    };
    let card = rsx! {
        AvatarStack { faces: group.faces.clone(), picture: group.icon.clone(), size: 36 }
        div { class: "min-w-0",
            div { class: "text-sm font-medium text-txt-primary truncate", {group.title.clone()} }
        }
    };
    let groups = vec![Tabs {
        title: texts.get("dm:groupSettings.general"),
        tabs: vec![
            Tab::new(GroupTab::Overview, texts.get("dm:groupSettings.overview")),
            Tab::new(GroupTab::Members, texts.get("common:labels.members")),
        ],
    }];
    rsx! {
        SettingsFrame {
            card,
            groups,
            open,
            onclose: move |()| people.windows.close(),
            match open() {
                GroupTab::Overview => rsx! {
                    Overview { id, group }
                },
                GroupTab::Members => rsx! {
                    Members { id, members: group.members }
                },
            }
        }
    }
}

#[component]
fn Overview(id: ConversationId, group: Group) -> Element {
    let texts = use_texts();
    let people = use_people();
    let form = use_group_form(id, &group);
    let close = use_callback(move |()| people.windows.close());
    let save = use_saving(form, close);
    let GroupForm {
        name,
        problem,
        is_busy,
        ..
    } = form;
    let is_mine = group.is_mine;
    let written = name.read().trim().chars().count();
    rsx! {
        div { class: "space-y-5",
            h2 { class: "{TITLE} mb-6", {texts.get("dm:groupSettings.overview")} }
            div { class: "flex flex-col items-center gap-3",
                GroupPicture { group: group.clone(), form, can_change: is_mine,
                    if is_mine {
                        div { class: "absolute inset-0 rounded-full bg-black/50 opacity-0 group-hover:opacity-100 transition-opacity flex flex-col items-center justify-center text-white text-[10px] font-medium",
                            Drawn { shape: CAMERA, size: 20 }
                            span { class: "mt-1", {texts.get("dm:groupSettings.clickToUpload")} }
                        }
                    }
                }
            }
            div {
                label { class: "block {LABEL} text-txt-tertiary", {texts.get("dm:groupSettings.nameLabel")} }
                input {
                    r#type: "text",
                    class: "input-standard w-full",
                    value: "{name}",
                    placeholder: group.plain,
                    disabled: !is_mine,
                    maxlength: "{NAME_MAX}",
                    "aria-label": texts.get("dm:groupSettings.nameAria"),
                    oninput: move |event| form.write(&event.value()),
                }
                if is_mine {
                    div { class: "text-[11px] text-txt-tertiary text-right mt-1",
                        {texts.fill("dm:groupSettings.nameCount", &[("current", &written), ("max", &NAME_MAX)])}
                    }
                }
            }
            if let Some(text) = problem() {
                Problem { text }
            }
            div { class: "flex items-center justify-end gap-2 pt-2",
                if is_mine {
                    button {
                        r#type: "button",
                        class: "px-3 py-1.5 text-sm text-txt-tertiary hover:text-txt-secondary transition-colors touch:min-h-10",
                        onclick: move |_| close.call(()),
                        {texts.get("common:actions.cancel")}
                    }
                    button {
                        r#type: "button",
                        class: "px-4 py-1.5 bg-accent-primary hover:bg-accent-primary/80 text-white text-sm font-medium rounded-full transition-colors disabled:opacity-50 disabled:cursor-not-allowed touch:min-h-10",
                        disabled: !form.is_changed() || is_busy(),
                        onclick: move |_| save.call(()),
                        {texts.get(if is_busy() { "common:states.saving" } else { "common:actions.save" })}
                    }
                } else {
                    button {
                        r#type: "button",
                        class: "px-4 py-1.5 bg-surface-elevated hover:bg-interactive-hover text-txt-primary text-sm font-medium rounded-full transition-colors touch:min-h-10",
                        onclick: move |_| close.call(()),
                        {texts.get("common:actions.close")}
                    }
                }
            }
            div { class: "pt-4 border-t border-border-soft",
                div { class: "{LABEL} text-txt-danger", {texts.get("dm:leave.title")} }
                p { class: "text-xs text-txt-tertiary mb-3", {texts.get("dm:leave.explanation")} }
                button {
                    r#type: "button",
                    class: "px-4 py-2 bg-accent-rose hover:bg-accent-rose/80 text-white text-sm font-medium rounded transition-colors touch:min-h-10",
                    onclick: move |_| people.ask(Question::LeaveGroup(id)),
                    {texts.get("dm:leave.title")}
                }
            }
        }
    }
}

#[component]
fn Members(id: ConversationId, members: Vec<UserId>) -> Element {
    let texts = use_texts();
    let people = use_people();
    let count = members.len();
    let is_full = count >= MOST_MEMBERS;
    rsx! {
        div { class: "space-y-4",
            div { class: "flex items-center justify-between",
                h2 { class: TITLE, {texts.get("common:labels.members")} }
                span { class: "text-[12px] text-txt-tertiary",
                    {texts.fill("dm:addMember.capacity", &[("current", &count), ("max", &MOST_MEMBERS)])}
                }
            }
            button {
                r#type: "button",
                class: "w-full flex items-center gap-2.5 px-3 py-2.5 rounded-md bg-accent-mint/10 hover:bg-accent-mint/20 text-accent-mint text-sm font-medium transition-colors disabled:opacity-50 disabled:cursor-not-allowed touch:min-h-10",
                disabled: is_full,
                onclick: move |_| people.windows.open(Window::AddToConversation(id)),
                Drawn { shape: PLUS, size: 16 }
                {texts.get("dm:groupSettings.addMember")}
                if is_full {
                    span { class: "ml-auto text-[11px] text-txt-tertiary", {texts.get("dm:groupSettings.groupFull")} }
                }
            }
            div { class: "space-y-0.5",
                for user in members {
                    GroupMember { key: "{user}", group: id, user }
                }
            }
        }
    }
}
