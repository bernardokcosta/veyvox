//! The pages in the settings of a channel or a category.

use dioxus::prelude::*;

use crate::{
    parts::Icon,
    pocket::shapes,
    texts::Texts,
    windows::{Tab, Tabs},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Page {
    #[default]
    Overview,
    Permissions,
    Webhooks,
}

impl Page {
    const fn name(self) -> &'static str {
        match self {
            Self::Overview => "spaces:settings.nav.tabs.overview",
            Self::Permissions => "spaces:permissions.title",
            Self::Webhooks => "spaces:webhooks.title",
        }
    }

    const fn shape(self) -> &'static str {
        const LINK: &str = "M13.19 8.688a4.5 4.5 0 011.242 7.244l-4.5 4.5a4.5 4.5 0 01-6.364-6.364l1.757-1.757m13.35-.622l1.757-1.757a4.5 4.5 0 00-6.364-6.364l-4.5 4.5a4.5 4.5 0 001.242 7.244";
        match self {
            Self::Overview => shapes::GENERAL,
            Self::Permissions => shapes::PRIVACY,
            Self::Webhooks => LINK,
        }
    }
}

/// The list of these pages.
pub(super) fn groups(pages: &[Page], texts: Texts) -> Vec<Tabs<Page>> {
    let tabs = pages.iter().map(|page| Tab {
        shape: Some(page.shape()),
        ..Tab::new(*page, texts.get(page.name()))
    });
    vec![Tabs {
        title: texts.get("spaces:settings.nav.general"),
        tabs: tabs.collect(),
    }]
}

/// Whose settings these are.
#[component]
pub(super) fn Named(
    shape: &'static str,
    name: String,
    /// What it is, or where.
    about: String,
) -> Element {
    rsx! {
        span { class: "tile",
            Icon { shape, size: 20 }
        }
        div { class: "min-w-0",
            div { class: "text-sm font-medium text-txt-primary truncate", {name} }
            div { class: "text-xs text-txt-tertiary truncate", {about} }
        }
    }
}
