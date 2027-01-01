//! The narrow strip at the left.

mod flyout;
mod hover_card;
pub(crate) mod menus;
pub(crate) mod moving;
pub(crate) mod space;

use dioxus::prelude::*;
use veyvox_client::world::arrangement::{Arrangement, Piece};
use veyvox_domain::ids::{ConversationId, SpaceId};
use veyvox_protocol::Status;

use self::{
    flyout::{Anchors, Flyout, FolderButton, Opened},
    menus::{LeaveSpace, use_folder_menu, use_space_menu},
    moving::{Movable, use_moving},
    space::SpaceButton,
};
use super::{conversations::keep_item, under::use_under};
use crate::{
    account::{use_api, use_view},
    desk::use_desk,
    layers::{Sorted, use_edges, use_menu},
    parts::{
        Avatar, AvatarStack, CountBadge, Face, Icon, Tooltip, shapes, status_class, status_text,
    },
    people::use_people,
    place::{Place, use_place},
    texts::use_texts,
    windows::{Window, use_windows},
    wording::{conversation_name, others},
};

/// Home, conversations and spaces.
#[component]
pub(super) fn Rail() -> Element {
    let place = use_place();
    let conversations = use_view(move |world| {
        let shown = world.rail_conversations(place().conversation()).into_iter();
        shown.map(|it| it.id).collect::<Vec<_>>()
    });
    let pieces = use_view(|world| Arrangement::of(world).pieces().collect::<Vec<_>>());
    let mut open = use_signal(|| None::<Opened>);
    let anchors = use_context_provider(Anchors::new);
    let mut leaving = use_signal(|| None::<SpaceId>);
    let moving = use_moving();
    let edges = use_edges(moving);
    let space_menu = use_space_menu(Callback::new(move |id| leaving.set(Some(id))));
    let folder_menu = use_folder_menu(Callback::new(move |id| {
        open.set(Some(Opened {
            id,
            is_renaming: true,
        }));
    }));
    let conversations = conversations.unwrap_or_default();
    let under = use_under();
    rsx! {
        nav {
            class: "w-[72px] bg-surface-base flex flex-col items-center py-3 overflow-y-auto flex-shrink-0 no-scrollbar select-none desktop:fixed desktop:inset-y-0 desktop:left-0 desktop:z-[100] desktop:glass-strip",
            style: "padding-bottom:{under}px;top:var(--titlebar-inset)",
            onmounted: move |event| edges.call(event),
            onmousemove: move |event| moving.follow(&event),
            HomeButton {}
            if !conversations.is_empty() {
                Divider {}
            }
            for id in conversations {
                ConversationButton { key: "{id}", id }
            }
            Divider {}
            for piece in pieces.unwrap_or_default() {
                match piece {
                    Piece::Space(id) => rsx! {
                        Movable {
                            key: "space-{id}",
                            moving,
                            piece,
                            onmenu: move |event| space_menu.call((id, event)),
                            SpaceButton { id }
                        }
                    },
                    Piece::Folder(id) => rsx! {
                        FolderButton {
                            key: "folder-{id}",
                            id,
                            moving,
                            open,
                            onmenu: folder_menu,
                        }
                    },
                }
            }
            Divider {}
            NewSpaces {}
        }
        Sorted { sorting: moving }
        if let Some(opened) = open() {
            for opened in [opened] {
                Flyout {
                    key: "{opened.id}",
                    opened,
                    anchor: anchors.get(opened.id),
                    moving,
                    onmenu: space_menu,
                    onclose: move |()| open.set(None),
                }
            }
        }
        if let Some(id) = leaving() {
            LeaveSpace { id, onclose: move |()| leaving.set(None) }
        }
    }
}

/// Makes a space, or joins one.
#[component]
fn NewSpaces() -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let can_create = use_can_create();
    rsx! {
        if can_create {
            Act {
                name: texts.get("spaces:sidebar.addSpace"),
                shape: shapes::NEW_SPACE,
                onclick: move |()| windows.open(Window::CreateSpace),
            }
        }
        Act {
            name: texts.get("spaces:sidebar.joinSpace"),
            shape: shapes::JOIN_SPACE,
            onclick: move |()| windows.open(Window::JoinSpace),
        }
    }
}

/// Whether somebody may make a space here. Asks the server.
pub(crate) fn use_can_create() -> bool {
    let api = use_api();
    let desk = use_desk();
    use_future(move || async move {
        let Some(api) = api.peek().clone() else {
            return;
        };
        // Without an answer the button is there, and the server says no.
        if let Ok(info) = api.instance_info().await {
            desk.change(|world| {
                world.space_creation_known(info.space_creation_open);
                Vec::new()
            });
        }
    });
    use_view(veyvox_client::world::World::can_create_spaces).unwrap_or_default()
}

#[component]
fn Act(name: String, shape: &'static str, onclick: Callback<()>) -> Element {
    let mut is_hovered = use_signal(|| false);
    let background = if is_hovered() {
        "rgb(var(--accent-mint) / 0.12)"
    } else {
        "rgb(var(--tint) / calc(0.04 * var(--tint-strength)))"
    };
    rsx! {
        div { class: "relative flex items-center mb-1.5 w-full justify-center flex-shrink-0",
            button {
                r#type: "button",
                class: "{BUTTON} rounded-[20px] hover:rounded-[13px] text-accent-mint",
                style: "background:{background}",
                title: name.clone(),
                "aria-label": name,
                onmouseenter: move |_| is_hovered.set(true),
                onmouseleave: move |_| is_hovered.set(false),
                onclick: move |_| onclick.call(()),
                Icon { shape, size: 20 }
            }
        }
    }
}

/// Above and below the spaces. Who has none sees only one.
#[component]
fn Divider() -> Element {
    rsx! {
        div { class: "w-8 h-[2px] bg-tint/[0.06] rounded-full mb-1.5 shrink-0 [&+&]:hidden" }
    }
}

/// One line of the strip, with the mark at its left edge.
#[component]
fn Row(is_active: bool, is_unread: bool, hovered: Signal<bool>, children: Element) -> Element {
    let mark = if is_active {
        "h-8"
    } else if hovered() {
        "h-4"
    } else if is_unread {
        "h-2"
    } else {
        "h-2 scale-0"
    };
    rsx! {
        div {
            class: "relative flex items-center mb-1.5 w-full justify-center",
            onmouseenter: move |_| hovered.set(true),
            onmouseleave: move |_| hovered.set(false),
            div { class: "absolute left-0 w-2 h-10 flex items-center",
                div { class: "bg-txt-primary rounded-r-full transition-all duration-200 origin-left {mark} w-1" }
            }
            {children}
        }
    }
}

const BUTTON: &str = "w-10 h-10 flex items-center justify-center duration-200 overflow-hidden [transition:border-radius_0.2s,background_0.2s,color_0.2s]";

/// Rounder while it is not open.
const fn corners(is_active: bool) -> &'static str {
    if is_active {
        "rounded-[13px]"
    } else {
        "rounded-[20px] hover:rounded-[13px]"
    }
}

const fn current(is_active: bool) -> Option<&'static str> {
    if is_active { Some("page") } else { None }
}

#[component]
fn HomeButton() -> Element {
    let texts = use_texts();
    let mut place = use_place();
    let hovered = use_signal(|| false);
    let is_active = matches!(place(), Place::Home(_));
    let asked = use_view(|world| u32::try_from(world.askers().count()).unwrap_or(u32::MAX));
    let asked = asked.unwrap_or_default();
    let background = if is_active || hovered() {
        "rgb(var(--accent-primary))"
    } else {
        "rgb(var(--home-idle))"
    };
    rsx! {
        Row { is_active, is_unread: false, hovered,
            div { class: "relative",
                button {
                    class: "{BUTTON} text-white {corners(is_active)}",
                    style: "background:{background}",
                    title: texts.get("spaces:sidebar.directMessages"),
                    "aria-current": current(is_active),
                    onclick: move |_| place.set(Place::Home(None)),
                    img {
                        class: "w-5 h-auto",
                        src: "/icons/logo-mark.png",
                        alt: texts.get("common:appName"),
                    }
                }
                if asked > 0 {
                    CountBadge {
                        count: asked,
                        label: texts.fill("spaces:sidebar.friendRequests", &[("n", &asked)]),
                    }
                }
            }
        }
    }
}

/// What the button of a conversation shows.
#[derive(Debug, Clone, PartialEq)]
struct ShownConversation {
    name: String,
    /// The one other person, or everybody else in a group.
    faces: Vec<Face>,
    is_group: bool,
    icon: Option<String>,
    status: Option<Status>,
    /// How many messages are unread, `None` if it is read.
    unread: Option<u32>,
}

#[component]
fn ConversationButton(id: ConversationId) -> Element {
    let texts = use_texts();
    let people = use_people();
    let menu = use_menu();
    let mut place = use_place();
    let hovered = use_signal(|| false);
    let is_active = place() == Place::Home(Some(id));
    let shown = use_view(move |world| {
        let conversation = world.conversation(id)?;
        let others = others(world, conversation);
        let partner = others.first().and_then(|id| world.person(*id));
        let is_group = conversation.owner_id.is_some();
        Some(ShownConversation {
            name: conversation_name(world, conversation, texts),
            faces: Face::of(world, others.iter().copied()),
            is_group,
            icon: conversation.icon.clone(),
            status: partner.filter(|_| !is_group).map(|partner| partner.status),
            unread: world
                .unread()
                .is_unread(id)
                .then(|| world.unread().messages(id).unwrap_or_default()),
        })
    });
    let Some(shown) = shown.flatten() else {
        return rsx! {};
    };
    let unread = shown.unread.filter(|count| *count > 0);
    rsx! {
        Row { is_active, is_unread: shown.unread.is_some(), hovered,
            Tooltip { text: shown.name.clone(),
                div { class: "relative",
                    button {
                        r#type: "button",
                        class: "w-10 h-10 flex items-center justify-center overflow-hidden [transition:border-radius_0.2s] {corners(is_active)}",
                        "aria-label": shown.name,
                        "aria-current": current(is_active),
                        onclick: move |_| place.set(Place::Home(Some(id))),
                        oncontextmenu: move |event| menu.open(&event, vec![keep_item(&people, id)]),
                        Pictures {
                            faces: shown.faces,
                            is_group: shown.is_group,
                            icon: shown.icon,
                            size: 40,
                        }
                    }
                    if let Some(status) = shown.status {
                        // Beside the button, whose rounded clip would cut it.
                        span { class: "absolute -bottom-0.5 -right-0.5 w-[14px] h-[14px] rounded-full bg-surface-base flex items-center justify-center pointer-events-none",
                            span { class: "w-2 h-2 rounded-full {status_class(status)}" }
                            span { class: "sr-only", {texts.get(status_text(status))} }
                        }
                    }
                    if let Some(count) = unread {
                        CountBadge {
                            count,
                            label: if count > 99 { texts.get("spaces:sidebar.dmUnreadMessagesOver99") } else { texts.count("spaces:sidebar.dmUnreadMessages", count.into()) },
                        }
                    }
                }
            }
        }
    }
}

/// The picture of a conversation.
#[component]
pub(crate) fn Pictures(
    faces: Vec<Face>,
    is_group: bool,
    icon: Option<String>,
    size: u16,
    #[props(!optional, default)] status: Option<Status>,
) -> Element {
    if is_group {
        return rsx! {
            AvatarStack { faces, picture: icon, size }
        };
    }
    let Some(face) = faces.into_iter().next() else {
        return rsx! {};
    };
    rsx! {
        Avatar {
            picture: face.picture,
            name: face.name,
            id: face.id.to_string(),
            color: face.color,
            size,
            status,
        }
    }
}
