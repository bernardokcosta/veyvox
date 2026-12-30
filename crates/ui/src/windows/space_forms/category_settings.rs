use dioxus::prelude::*;
use veyvox_client::api::Scope;
use veyvox_domain::{
    ids::{CategoryId, SpaceId},
    permissions::Permissions,
};
use veyvox_protocol::channels::EditCategory;

use super::{
    overview::Overview,
    pages::{Page, Pages},
};
use crate::{
    account::{use_api, use_view},
    layers::{Confirm, Danger},
    texts::use_texts,
    windows::{
        permissions::{CATEGORY, OverridesEditor, use_overrides},
        space_parts::{Reply, Rich},
        use_windows,
    },
};

const FOLDER: &str =
    "M10 4H4c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V8c0-1.1-.9-2-2-2h-8l-2-2z";

fn normal_name(written: &str) -> String {
    written.trim().to_owned()
}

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
    let mut wanted = use_signal(|| Page::Overview);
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
    let rename = move |(name, done): (String, Reply)| {
        let Some(api) = api.peek().clone() else {
            return;
        };
        problem.set(None);
        spawn(async move {
            let change = EditCategory {
                name: Some(name),
                position: None,
            };
            let answer = api.change_category(category, &change).await;
            if let Err(failure) = &answer {
                problem.set(Some(texts.failure(failure)));
            }
            done.call(answer.map(|_| ()));
        });
    };
    let delete = move |()| {
        let Some(api) = api.peek().clone().filter(|_| !is_deleting()) else {
            return;
        };
        is_deleting.set(true);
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
    let Some(shown) = shown else {
        return rsx! {};
    };

    let overview = texts.get("spaces:settings.nav.tabs.overview");
    let mut pages = vec![(Page::Overview, overview)];
    if shown.can_share {
        pages.push((Page::Permissions, texts.get("spaces:permissions.title")));
    }
    let open = if shown.can_share {
        wanted()
    } else {
        Page::Overview
    };
    let named = [("name", &shown.name as &dyn std::fmt::Display)];
    rsx! {
        Pages {
            title: texts.get("spaces:category.settings.title"),
            pages,
            open,
            onopen: move |page| wanted.set(page),
            if open == Page::Permissions {
                OverridesEditor {
                    space,
                    overrides,
                    bits: CATEGORY,
                    unhide_note: texts.get("spaces:category.settings.private.unhideOnSave"),
                }
            } else {
                Overview {
                    texts_in: "spaces:category.settings",
                    label: texts.get("spaces:category.settings.categoryLabel"),
                    name: shown.name.clone(),
                    icon: FOLDER,
                    normal: move |written: String| normal_name(&written),
                    can_manage: shown.can_manage,
                    can_share: shown.can_share,
                    space,
                    overrides,
                    problem,
                    onrename: rename,
                    ondelete: move |()| is_asking.set(true),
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
                Rich { pieces: texts.pieces("spaces:category.delete.description", &named) }
            }
        }
    }
}
