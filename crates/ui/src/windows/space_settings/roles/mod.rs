//! The roles of a space: how they rank, what they allow, and how the owner is shown.

mod edit;
mod names;
mod order;
mod owner;

use dioxus::prelude::*;
use veyvox_domain::ids::{RoleId, SpaceId};
use veyvox_protocol::spaces::CreateRole;

use self::names::unused_name;
use crate::{
    account::{use_api, use_view},
    desk::use_desk,
    parts::Drawn,
    texts::use_texts,
    windows::space_parts::{Failed, PageTitle, SmallTitle},
};

/// What is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    List,
    Role {
        id: RoleId,
        /// It was made a moment ago.
        is_new: bool,
    },
    Owner,
}

/// The page with the roles.
#[component]
pub(super) fn Roles(space: SpaceId) -> Element {
    let mut view = use_signal(|| View::List);
    let onback = move |()| view.set(View::List);
    match view() {
        View::List => rsx! {
            List { space, onopen: move |next| view.set(next) }
        },
        View::Role { id, is_new } => rsx! {
            for id in [id] {
                edit::EditRole {
                    key: "{id}",
                    space,
                    id,
                    is_new,
                    onback,
                    oncopied: move |id| view.set(View::Role { id, is_new: true }),
                }
            }
        },
        View::Owner => rsx! {
            owner::EditOwner { space, onback }
        },
    }
}

#[component]
fn List(space: SpaceId, onopen: Callback<View>) -> Element {
    const PLUS: &str = "M12 5v14M5 12h14";
    let texts = use_texts();
    let api = use_api();
    let desk = use_desk();
    let mut problem = use_signal(|| None::<String>);
    let mut is_busy = use_signal(|| false);
    let known = use_view(move |world| {
        let known = world.space(space)?;
        let names = known.roles.values().map(|role| role.name.clone());
        // A new role starts right above the one that everybody has.
        let can_create = world.standing(known, world.me().id).can_manage_role_at(1);
        Some((names.collect::<Vec<_>>(), can_create))
    });
    let (names, can_create) = known.flatten().unwrap_or_default();
    let create = move |_| {
        let Some(api) = api.peek().clone().filter(|_| !is_busy()) else {
            return;
        };
        let role = CreateRole {
            name: Some(unused_name(&texts.get("spaces:roles.defaultName"), &names)),
            ..CreateRole::default()
        };
        problem.set(None);
        is_busy.set(true);
        spawn(async move {
            match api.create_role(space, &role).await {
                Ok(role) => {
                    let id = role.id;
                    // It is opened now. That the others made room follows.
                    desk.change(|world| {
                        world.role_saved(space, role);
                        Vec::new()
                    });
                    onopen.call(View::Role { id, is_new: true });
                }
                Err(failure) => {
                    problem.set(Some(texts.failure(&failure)));
                    is_busy.set(false);
                }
            }
        });
    };
    rsx! {
        div { class: "space-y-5",
            div {
                PageTitle { text: texts.get("spaces:roles.title") }
                p { class: "text-xs text-txt-tertiary mt-1", {texts.get("spaces:roles.description")} }
            }
            if let Some(problem) = problem() {
                Failed { text: problem }
            }
            div {
                div { class: "flex items-end justify-between gap-3 mb-2",
                    div { class: "min-w-0",
                        SmallTitle { text: texts.get("spaces:roles.listHeading"), gap: "" }
                        p { class: "text-xs text-txt-tertiary mt-0.5", {texts.get("spaces:roles.hierarchyHint")} }
                    }
                    button {
                        r#type: "button",
                        class: "btn btn-small btn-primary flex-shrink-0",
                        disabled: is_busy() || !can_create,
                        onclick: create,
                        Drawn { shape: PLUS, size: 14 }
                        if is_busy() {
                            {texts.get("spaces:roles.creating")}
                        } else {
                            {texts.get("spaces:roles.create")}
                        }
                    }
                }
                div { class: "card p-2",
                    div { class: "mb-2 pb-2 border-b border-tint/[0.06]",
                        owner::OwnerEntry { space, onopen: move |()| onopen.call(View::Owner) }
                    }
                    order::Order {
                        space,
                        onopen: move |id| onopen.call(View::Role { id, is_new: false }),
                    }
                }
            }
        }
    }
}
