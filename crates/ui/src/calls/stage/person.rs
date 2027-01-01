//! The tile of somebody: their camera, or their picture.

use dioxus::prelude::*;
use veyvox_call::Receive;

use super::{
    super::{Film, Fit, Participant, tiles::Tile, use_call, use_person_menu, use_phone},
    Lead, Showing,
    marks::{MarkRow, use_marks},
};
use crate::{
    account::use_view,
    layers::{Item, use_menu},
    parts::{Avatar, BotBadge, Face},
    texts::use_texts,
};

pub(super) const SPEAKING: &str = "bg-surface-base rounded-xl ring-[3px] ring-status-online shadow-[0_0_12px_rgba(134,239,172,0.25)]";
pub(super) const QUIET: &str =
    "bg-surface-base rounded-xl ring-1 ring-tint/[0.06] hover:ring-tint/10";

/// Whether somebody speaks at the moment. Every tile asks for itself: it changes often.
pub(super) fn use_speaks(person: Participant) -> bool {
    use_call(move |session| session.speaks(person.id) || person.is_own && session.is_speaking())
}

/// Their name and picture. A tile is always about the same person.
pub(super) fn use_face(person: Participant) -> Face {
    let face = use_view(move |world| Face::of(world, [person.id]).pop());
    face.flatten().unwrap_or_else(|| Face {
        id: person.id,
        name: person.id.to_string(),
        picture: None,
        color: None,
    })
}

#[component]
pub(super) fn PersonTile(
    tile: Tile,
    showing: Showing,
    #[props(!optional)] lead: Option<Lead>,
) -> Element {
    let person = tile.person;
    let texts = use_texts();
    let phone = use_phone();
    let menu = use_menu();
    let person_menu = use_person_menu();
    let marks = use_marks(person)();
    let is_speaking = use_speaks(person) && marks.can_speak();
    let face = use_face(person);
    let is_bot = use_view(move |world| world.person(person.id).is_some_and(|it| it.is_bot));
    let (room, is_received) = use_call(move |session| {
        let is_closed =
            session.is_camera_closed(person.id) || session.settings().receive == Receive::Audio;
        (session.room(), person.is_own || !is_closed)
    });
    let is_filmed = person.has_camera && is_received;
    let has_pictures = is_filmed && phone.picture_size(tile.view()).is_some();
    let frame = match (showing.floats.is_some(), is_speaking) {
        (true, _) => "bg-black",
        (false, true) => SPEAKING,
        (false, false) => QUIET,
    };
    rsx! {
        div {
            class: "relative overflow-hidden flex items-center justify-center group h-full w-full {frame}",
            oncontextmenu: move |event| {
                let mut items = Vec::from_iter(lead.map(|lead| lead.item(texts)));
                items.push(Item::Line);
                if let Some(room) = room.filter(|_| !person.is_own) {
                    items.extend(person_menu.items(person.id, room.id));
                }
                if items.iter().any(|item| !matches!(item, Item::Line)) {
                    menu.open(&event, items);
                }
            },
            if !has_pictures {
                div {
                    class: "absolute inset-0 flex flex-col items-center justify-center gap-3 [container-type:size]",
                    class: if showing.floats.is_some() { "bg-black" } else { "bg-surface-channel" },
                    div { class: "relative flex {IN_A_LOW_TILE}",
                        Avatar {
                            picture: face.picture.clone(),
                            name: face.name.clone(),
                            id: person.id.to_string(),
                            color: face.color.clone(),
                            size: if showing.is_large { 100 } else { 64 },
                        }
                        if is_speaking {
                            div {
                                class: "absolute -inset-1.5 rounded-full ring-[3px] ring-status-online",
                                class: if !showing.is_still { "animate-pulse" },
                            }
                        }
                    }
                }
            }
            if is_filmed {
                div {
                    class: "absolute inset-0",
                    class: if has_pictures && showing.is_large { "bg-black" },
                    Film {
                        view: tile.view(),
                        fit: if showing.is_large { Fit::Whole } else { Fit::Filled },
                    }
                }
            }
            Caption { showing,
                div { class: "flex items-center gap-1.5 min-w-0",
                    Name { name: face.name, is_large: showing.is_large }
                    if is_bot == Some(true) {
                        BotBadge {}
                    }
                    if person.is_own {
                        You {}
                    }
                }
                div { class: "flex items-center gap-1 flex-shrink-0", MarkRow { marks } }
            }
        }
    }
}

/// Makes room for the name below the picture of somebody.
const IN_A_LOW_TILE: &str = "[@container(max-height:110px)]:scale-[0.65] [@container(max-height:110px)]:-translate-y-2 \
     [@container(max-height:80px)]:scale-[0.45]";

/// The dark edge at the bottom of a tile.
#[component]
pub(super) fn Caption(showing: Showing, children: Element) -> Element {
    let floats = showing.floats.map_or_else(String::new, |class| {
        format!("pointer-events-none transition-opacity {class}")
    });
    rsx! {
        div { class: "absolute bottom-0 left-0 right-0 px-3 py-2 bg-gradient-to-t from-black/70 via-black/30 to-transparent {floats}",
            div { class: "flex items-center justify-between gap-2", {children} }
        }
    }
}

#[component]
pub(super) fn Name(name: String, is_large: bool) -> Element {
    rsx! {
        span {
            class: "font-semibold text-white truncate",
            class: if is_large { "text-base" } else { "text-[13px]" },
            {name}
        }
    }
}

#[component]
pub(super) fn You() -> Element {
    let texts = use_texts();
    rsx! {
        span { class: "text-[10px] text-white/40 font-medium", {texts.get("voice:badges.you")} }
    }
}
