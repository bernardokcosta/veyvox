//! The buttons of spaces.

use dioxus::prelude::*;
use veyvox_client::world::{World, alerts::is_muted, spaces::JoinedSpace};
use veyvox_domain::ids::SpaceId;

use super::{BUTTON, Row, corners, current, hover_card::VoiceCard};
use crate::{
    account::use_view,
    host::now_ms,
    parts::{
        CountBadge, Icon, Tooltip, initial, picture_address, shapes, shortened, space_gradient,
    },
    place::{Place, use_place},
    texts::use_texts,
};

/// What the button of a space shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ShownSpace {
    pub(crate) id: SpaceId,
    pub(crate) name: String,
    pub(crate) icon: Option<String>,
    color: Option<String>,
    pub(crate) is_unread: bool,
    mentions: u32,
    pub(crate) is_in_call: bool,
    is_muted: bool,
}

impl ShownSpace {
    pub(crate) fn of(world: &World, space: &JoinedSpace) -> Self {
        let setting = world.notification_setting(space.space.id, None);
        Self {
            id: space.space.id,
            name: space.space.name.clone(),
            icon: space.space.icon.clone(),
            color: space.space.avatar_color.clone(),
            is_unread: world.is_space_unread(space),
            mentions: world.space_mentions(space),
            is_in_call: world.is_space_in_call(space),
            is_muted: setting.is_some_and(|it| is_muted(it, now_ms())),
        }
    }

    pub(crate) fn background(&self) -> String {
        if self.icon.is_some() {
            return String::new();
        }
        let gradient = space_gradient(&self.id.to_string(), self.color.as_deref());
        format!("background:{}", gradient.css())
    }
}

#[component]
pub(super) fn SpaceButton(id: SpaceId) -> Element {
    let mut place = use_place();
    let hovered = use_signal(|| false);
    let is_active = place().space() == Some(id);
    let shown = use_view(move |world| world.space(id).map(|it| ShownSpace::of(world, it)));
    let Some(shown) = shown.flatten() else {
        return rsx! {};
    };
    rsx! {
        Row { is_active, is_unread: shown.is_unread, hovered,
            Tooltip { text: shown.name.clone(), is_off: shown.is_in_call,
                VoiceCard { space: id, name: shown.name.clone(),
                    div { class: "relative",
                        button {
                            class: "{BUTTON} text-white {corners(is_active)}",
                            style: shown.background(),
                            "aria-label": "{shown.name}",
                            "aria-current": current(is_active),
                            onclick: move |_| place.set(Place::Space(id, None)),
                            if let Some(icon) = &shown.icon {
                                img {
                                    class: "w-full h-full object-cover",
                                    src: picture_address(icon),
                                    alt: "",
                                }
                            } else {
                                span { class: "text-[15px] font-bold", {initial(&shown.name)} }
                            }
                        }
                        Marks { space: shown.clone() }
                    }
                }
            }
        }
    }
}

/// What is waiting in a space, at the corner of its picture, or that people are in a call.
#[component]
pub(crate) fn Marks(space: ShownSpace) -> Element {
    let texts = use_texts();
    if space.mentions > 0 {
        let count = shortened(space.mentions);
        return rsx! {
            CountBadge {
                count: space.mentions,
                label: texts.fill("spaces:sidebar.space.unreadMentions", &[("n", &count)]),
                muted: space.is_muted,
            }
        };
    }
    rsx! {
        if space.is_in_call {
            CallMark { label: texts.get("spaces:sidebar.space.voiceActive") }
        }
    }
}

/// Somebody is in a call there.
#[component]
pub(super) fn CallMark(label: String) -> Element {
    rsx! {
        span { class: "absolute -right-1.5 -top-1.5 z-10 pointer-events-none",
            span {
                "aria-hidden": "true",
                class: "flex items-center justify-center w-[18px] h-[18px] rounded-full bg-accent-mint text-surface-base ring-2 ring-surface-base",
                Icon { shape: shapes::VOICE, size: 11 }
            }
            span { class: "sr-only", {label} }
        }
    }
}

#[component]
pub(super) fn SmallSpace(space: ShownSpace) -> Element {
    if let Some(icon) = &space.icon {
        return rsx! {
            img {
                class: "w-full h-full object-cover rounded-[3px]",
                src: picture_address(icon),
                alt: "",
            }
        };
    }
    rsx! {
        div {
            class: "w-full h-full rounded-[3px] flex items-center justify-center text-white",
            style: space.background(),
            span { class: "text-[7px] font-bold leading-none", {initial(&space.name)} }
        }
    }
}
