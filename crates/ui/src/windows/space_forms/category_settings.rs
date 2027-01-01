use dioxus::prelude::*;
use veyvox_client::api::Scope;
use veyvox_domain::{
    ids::{CategoryId, SpaceId},
    permissions::Permissions,
};
use veyvox_protocol::channels::{EditCategory, EditChannel};

use super::{
    overview::{Kind, Look, Overview, Reply},
    pages::{Named, Page, groups},
};
use crate::{
    account::{use_api, use_view},
    layers::{Confirm, Danger},
    parts::shapes::LOCK,
    texts::use_texts,
    windows::{
        SettingsFrame,
        permissions::{CATEGORY, OverridesEditor, use_overrides},
        space_parts::{Failed, PageTitle, Rich},
        use_windows,
    },
};

/// What the window shows of a category.
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    name: String,
    can_manage: bool,
    can_share: bool,
}

/// The settings of a category.
#[component]
pub(in super::super) fn CategorySettings(space: SpaceId, category: CategoryId) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let api = use_api();
    let mut open = use_signal(Page::default);
    let mut is_asking = use_signal(|| false);
    let mut is_deleting = use_signal(|| false);
    let mut problem = use_signal(|| None::<String>);
    let shown = use_view(move |world| {
        let space = world.space(space)?;
        Some(Shown {
            name: space.categories.get(&category)?.name.clone(),
            can_manage: space.my_permissions.contains(Permissions::MANAGE_CHANNELS),
            can_share: space.my_permissions.contains(Permissions::MANAGE_ROLES),
        })
    });
    let shown = shown.flatten();
    let state = use_memo(use_reactive!(|shown| shown));
    let overrides = use_overrides(move || {
        let can_share = state.read().as_ref()?.can_share;
        can_share.then_some(Scope::Category(category))
    });
    // It was deleted.
    use_effect(move || {
        if state.read().is_none() {
            windows.close();
        }
    });
    let rename = move |(change, done): (EditChannel, Reply)| {
        let Some(api) = api.peek().clone() else {
            return;
        };
        spawn(async move {
            let change = EditCategory {
                name: change.name,
                position: None,
            };
            let answer = api.change_category(category, &change).await;
            done.call(answer.map(|_| ()));
        });
    };
    let delete = move |()| {
        let Some(api) = api.peek().clone().filter(|_| !is_deleting()) else {
            return;
        };
        is_deleting.set(true);
        problem.set(None);
        spawn(async move {
            match api.delete_category(category).await {
                Ok(()) => windows.close(),
                Err(failure) => {
                    problem.set(Some(texts.failure(&failure)));
                    is_asking.set(false);
                }
            }
            is_deleting.set(false);
        });
    };
    let mut pages = vec![Page::Overview];
    if shown.as_ref().is_some_and(|shown| shown.can_share) {
        pages.push(Page::Permissions);
    }
    // What somebody was looking at can be taken from them.
    let is_there = pages.contains(&open());
    use_effect(use_reactive!(|is_there| if !is_there {
        open.set(Page::Overview);
    }));
    let Some(shown) = shown else {
        return rsx! {};
    };

    let kind = Kind::Category;
    let is_private = overrides.is_private(space);
    let named = [("name", &shown.name as &dyn std::fmt::Display)];
    rsx! {
        SettingsFrame {
            card: rsx! {
                Named {
                    shape: if is_private { LOCK } else { kind.shape() },
                    name: shown.name.clone(),
                    about: texts.get("spaces:category.settings.categoryLabel"),
                }
            },
            groups: groups(&pages, texts),
            open,
            onclose: move |()| windows.close(),
            div { class: "settings-page",
                if is_there && open() == Page::Permissions {
                    div { class: "space-y-5",
                        PageTitle { text: texts.get("spaces:permissions.title") }
                        OverridesEditor {
                            space,
                            overrides,
                            bits: CATEGORY,
                            unhide_note: texts.get("spaces:category.settings.private.unhideOnSave"),
                        }
                    }
                } else {
                    Overview {
                        kind,
                        saved: Look { name: shown.name.clone(), ..Look::default() },
                        can_manage: shown.can_manage,
                        can_share: shown.can_share,
                        space,
                        overrides,
                        onsave: rename,
                        ondelete: move |()| is_asking.set(true),
                    }
                    if let Some(problem) = problem() {
                        div { class: "mt-5", Failed { text: problem } }
                    }
                }
            }
        }
        if is_asking() {
            Confirm {
                title: texts.fill("spaces:category.delete.title", &named),
                label: texts.get("spaces:category.delete.confirm"),
                danger: Danger::High,
                is_busy: is_deleting(),
                onconfirm: delete,
                onclose: move |()| is_asking.set(false),
                Rich { pieces: texts.pieces(kind.warning(), &named) }
            }
        }
    }
}
