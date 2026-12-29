//! Who else could have an override.

use dioxus::prelude::*;
use veyvox_domain::ids::{RoleId, UserId};

use super::editor::{ShownMember, ShownRole};
use crate::{
    parts::Icon,
    texts::use_texts,
    windows::space_parts::{Field, PLUS},
};

/// How many people are shown at once. The search finds the others.
const SHOWN: usize = 20;
const SEARCH_MOST: usize = 100;
const ROW: &str = "w-full flex items-center gap-2 px-2.5 py-1.5 text-sm text-txt-secondary hover:text-txt-primary hover:bg-interactive-hover rounded transition-colors touch:min-h-10";

/// The button that opens a list, and the list instead of it.
#[component]
fn Opening(is_open: Signal<bool>, label: String, children: Element) -> Element {
    let texts = use_texts();
    let mut is_open = is_open;
    rsx! {
        div { class: "mt-2 relative",
            if is_open() {
                div {
                    class: "glass rounded-lg overflow-hidden",
                    onkeydown: move |event| {
                        if event.key() == Key::Named(NamedKey::Escape) {
                            event.stop_propagation();
                            is_open.set(false);
                        }
                    },
                    {children}
                    div { class: "border-t border-tint/[0.04] p-1.5",
                        button {
                            r#type: "button",
                            class: "w-full text-xs text-txt-tertiary hover:text-txt-secondary px-2.5 py-1 transition-colors touch:min-h-10",
                            onclick: move |_| is_open.set(false),
                            {texts.get("common:actions.cancel")}
                        }
                    }
                }
            } else {
                button {
                    r#type: "button",
                    class: "flex items-center gap-1.5 text-[13px] text-txt-tertiary hover:text-txt-secondary transition-colors",
                    onclick: move |_| is_open.set(true),
                    Icon { shape: PLUS, size: 14 }
                    {label}
                }
            }
        }
    }
}

#[component]
pub(super) fn RolePicker(roles: Vec<ShownRole>, onpick: Callback<RoleId>) -> Element {
    let texts = use_texts();
    let mut is_open = use_signal(|| false);
    rsx! {
        Opening { is_open, label: texts.get("spaces:permissions.addRole"),
            div { class: "p-1.5 max-h-48 overflow-y-auto scrollbar-thin",
                if roles.is_empty() {
                    div { class: "px-2.5 py-1.5 text-xs text-txt-tertiary",
                        {texts.get("spaces:permissions.noMoreRoles")}
                    }
                }
                for role in roles {
                    button {
                        key: "{role.id}",
                        r#type: "button",
                        class: "{ROW}",
                        onclick: move |_| {
                            is_open.set(false);
                            onpick.call(role.id);
                        },
                        span {
                            class: "w-2.5 h-2.5 rounded-full flex-shrink-0",
                            style: "background-color:{role.color}",
                        }
                        {role.name}
                    }
                }
            }
        }
    }
}

/// Everybody whose names have `search` in them, as many as fit.
fn found<'a>(members: &'a [ShownMember], search: &str) -> impl Iterator<Item = &'a ShownMember> {
    let search = search.trim().to_lowercase();
    let is_found = move |name: &str| name.to_lowercase().contains(&search);
    members
        .iter()
        .filter(move |member| is_found(&member.name) || is_found(&member.username))
        .take(SHOWN)
}

#[component]
pub(super) fn MemberPicker(members: Vec<ShownMember>, onpick: Callback<UserId>) -> Element {
    let texts = use_texts();
    let mut is_open = use_signal(|| false);
    let mut search = use_signal(String::new);
    let found: Vec<_> = found(&members, &search.read()).cloned().collect();
    rsx! {
        Opening { is_open, label: texts.get("spaces:permissions.addMember"),
            div { class: "p-1.5",
                Field {
                    text: search(),
                    name: texts.get("common:labels.searchMembers"),
                    placeholder: texts.get("common:labels.searchMembers"),
                    most: SEARCH_MOST,
                    class: "input-search w-full mb-1",
                    is_first: true,
                    onchange: move |text| search.set(text),
                }
            }
            div { class: "px-1.5 max-h-48 overflow-y-auto scrollbar-thin",
                if found.is_empty() {
                    div { class: "px-2.5 py-1.5 text-xs text-txt-tertiary",
                        {texts.get("common:labels.noMembersFound")}
                    }
                }
                for member in found {
                    button {
                        key: "{member.id}",
                        r#type: "button",
                        class: "{ROW}",
                        onclick: move |_| {
                            is_open.set(false);
                            search.set(String::new());
                            onpick.call(member.id);
                        },
                        span { class: "truncate", {member.name.clone()} }
                        if member.name != member.username {
                            span { class: "text-txt-tertiary text-xs truncate", "@{member.username}" }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(id: u64, name: &str) -> ShownMember {
        ShownMember {
            id: UserId::new(id),
            name: name.to_owned(),
            username: format!("user{id}"),
            is_above: false,
        }
    }

    #[test]
    fn people_are_found_by_both_of_their_names() {
        let members = [member(1, "Alice"), member(2, "Bob")];
        let names = |search| -> Vec<_> { found(&members, search).map(|it| it.id.get()).collect() };
        assert_eq!(names(" ali "), [1]);
        assert_eq!(names("USER2"), [2]);
        assert_eq!(names(""), [1, 2]);
    }

    #[test]
    fn a_large_space_shows_only_some_of_its_people() {
        let members: Vec<_> = (0..50).map(|id| member(id, "Somebody")).collect();
        assert_eq!(found(&members, "").count(), SHOWN);
    }
}
