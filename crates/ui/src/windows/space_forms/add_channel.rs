use dioxus::prelude::*;
use veyvox_domain::ids::{CategoryId, SpaceId};

use super::{create_category::CreateCategory, create_channel::CreateChannel};
use crate::{
    layers::Dialog,
    pocket::shapes::FOLDER,
    texts::use_texts,
    windows::{space_parts::Ways, use_windows},
};

/// Made of lines, as all pictures in these windows.
pub(super) const HASH: &str = "M5.25 8.25h15m-16.5 7.5h15m-1.8-13.5l-3.9 19.5m-2.1-19.5l-3.9 19.5";

/// What can be made in a space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum What {
    Channel,
    Category,
}

/// Makes a channel, in this category to begin with, or a category. What was written in one stays
/// while somebody looks at the other.
#[component]
pub(in super::super) fn AddChannel(
    space: SpaceId,
    #[props(!optional)] category: Option<CategoryId>,
) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let mut chosen = use_signal(|| What::Channel);
    let ways = vec![
        (
            What::Channel,
            texts.get("spaces:channel.settings.channelLabel"),
            HASH,
        ),
        (
            What::Category,
            texts.get("spaces:category.settings.categoryLabel"),
            FOLDER,
        ),
    ];
    rsx! {
        Dialog {
            title: texts.get("spaces:channels.add"),
            is_bare: true,
            onclose: move |()| windows.close(),
            Ways { ways, chosen: chosen(), onchoose: move |what| chosen.set(what) }
            CreateChannel { space, category, is_shown: chosen() == What::Channel }
            CreateCategory { space, is_shown: chosen() == What::Category }
        }
    }
}
