//! Making somebody else the owner of a space.

use dioxus::prelude::*;
use veyvox_client::world::World;
use veyvox_domain::ids::{SpaceId, UserId};

use super::Field;
use crate::{
    account::{use_api, use_view},
    parts::{Avatar, Tone, use_toasts},
    texts::use_texts,
};

/// How long what is searched for can be.
const SEARCH_MOST: usize = 100;

/// Somebody who can become the owner.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Heir {
    pub(crate) id: UserId,
    pub(crate) name: String,
    username: String,
    picture: Option<String>,
    color: Option<String>,
}

/// Everybody in the space but oneself, by name.
fn heirs(world: &World, space: SpaceId) -> Vec<Heir> {
    let members = world.space(space).into_iter();
    let others = members
        .flat_map(|space| space.members.keys())
        .filter(|id| **id != world.me().id)
        .filter_map(|id| world.person(*id));
    let mut heirs: Vec<_> = others
        .map(|person| Heir {
            id: person.id,
            name: person.shown_name().to_owned(),
            username: person.username.clone(),
            picture: person.avatar.clone(),
            color: person.avatar_color.clone(),
        })
        .collect();
    heirs.sort_by_cached_key(|heir| heir.name.to_lowercase());
    heirs
}

/// Lets somebody choose who is the owner next.
#[component]
pub(crate) fn Heirs(
    space: SpaceId,
    /// How large the pictures are.
    size: u16,
    /// Around the list.
    class: String,
    onchoose: Callback<Heir>,
) -> Element {
    let texts = use_texts();
    let mut search = use_signal(String::new);
    let all = use_view(move |world| heirs(world, space)).unwrap_or_default();
    let words = search.read().trim().to_lowercase();
    let found: Vec<_> = all
        .into_iter()
        .filter(|heir| {
            heir.name.to_lowercase().contains(&words)
                || heir.username.to_lowercase().contains(&words)
        })
        .collect();
    rsx! {
        Field {
            text: search(),
            name: texts.get("common:labels.searchMembers"),
            placeholder: texts.get("common:labels.searchMembers"),
            most: SEARCH_MOST,
            class: "input-search w-full",
            is_first: true,
            onchange: move |text| search.set(text),
        }
        div { class: "overflow-y-auto scrollbar-thin space-y-0.5 {class}",
            if found.is_empty() {
                p { class: "text-xs text-txt-tertiary text-center py-3", {texts.get("common:labels.noMembersFound")} }
            }
            for heir in found {
                button {
                    key: "{heir.id}",
                    r#type: "button",
                    class: "w-full flex items-center gap-2.5 px-2 py-1.5 rounded-md hover:bg-tint/[0.06] transition-colors touch:min-h-10",
                    onclick: move |_| onchoose.call(heir.clone()),
                    Avatar {
                        picture: heir.picture.clone(),
                        name: heir.name.clone(),
                        id: "{heir.id}",
                        color: heir.color.clone(),
                        size,
                    }
                    div { class: "flex flex-col items-start min-w-0",
                        span { class: "text-sm text-txt-primary truncate max-w-full", {heir.name.clone()} }
                        if heir.name != heir.username {
                            span { class: "text-[11px] text-txt-tertiary truncate max-w-full", {heir.username.clone()} }
                        }
                    }
                }
            }
        }
    }
}

/// Hands a space over.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Transfer {
    is_busy: Signal<bool>,
    to: Callback<Heir>,
}

impl Transfer {
    pub(crate) fn is_busy(self) -> bool {
        (self.is_busy)()
    }

    pub(crate) fn to(self, heir: Heir) {
        self.to.call(heir);
    }
}

/// `ondone` is told when somebody else is the owner.
pub(crate) fn use_transfer(space: SpaceId, ondone: Callback<()>) -> Transfer {
    let api = use_api();
    let texts = use_texts();
    let toasts = use_toasts();
    let mut is_busy = use_signal(|| false);
    let to = use_callback(move |heir: Heir| {
        let Some(api) = api.peek().clone().filter(|_| !is_busy()) else {
            return;
        };
        is_busy.set(true);
        spawn(async move {
            let answer = api.transfer_space(space, heir.id).await;
            is_busy.set(false);
            match answer {
                Ok(_) => {
                    let named = [("name", &heir.name as &dyn std::fmt::Display)];
                    let text = texts.fill("spaces:ownership.success", &named);
                    toasts.show(Tone::Success, text);
                    ondone.call(());
                }
                Err(failure) => toasts.warn(texts.failure(&failure)),
            }
        });
    });
    Transfer { is_busy, to }
}
