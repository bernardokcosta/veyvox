//! The spaces, and the channels of one of them.

use dioxus::prelude::*;
use veyvox_client::world::rail::Entry;
use veyvox_domain::{
    ids::{CategoryId, ConversationId, ItemId, SpaceId},
    permissions::Permissions,
};

use super::{Root, folder::FolderSheet, join::JoinSheet, shapes, use_pocket};
use crate::{
    account::use_view,
    desk::use_desk,
    frame::{
        channels::{
            ShownCategory, ShownChannel, ShownSection, ShownSpace as ShownChannels,
            menus::{DELETE, DeleteCategory, use_category_menu},
            use_closed_categories,
        },
        rail::{
            menus::{LeaveSpace, use_folder_menu, use_space_menu},
            space::{Marks, ShownSpace},
            use_can_create,
        },
        voice::GuestsOf,
    },
    layers::{Confirm, Item, Sheet, action, use_menu},
    layout::use_layout,
    parts::{self, Drawn, Icon, initial, picture_address},
    people::{Mascot, Mood},
    place::{Place, use_place},
    texts::use_texts,
    windows::{SpaceTab, Window, use_windows},
};

/// A round button of the strip.
const BUTTON: &str =
    "w-10 h-10 rounded-2xl flex items-center justify-center flex-shrink-0 transition-all";

#[component]
pub(super) fn SpacesScreen() -> Element {
    let pocket = use_pocket();
    let open = pocket.trail.read().space();
    rsx! {
        div { class: "flex h-full",
            Strip { open }
            div { class: "flex-1 flex flex-col min-w-0 bg-surface-channel",
                // Another space is another one from scratch.
                for id in open {
                    Channels { key: "{id}", id }
                }
            }
        }
    }
}

/// An icon of the strip.
#[derive(Debug, Clone, PartialEq)]
enum Shown {
    Space(ShownSpace),
    Folder(ShownFolder),
}

#[derive(Debug, Clone, PartialEq)]
struct ShownFolder {
    id: ItemId,
    name: Option<String>,
    color: Option<String>,
    is_unread: bool,
    spaces: Vec<SpaceId>,
}

#[component]
fn Strip(#[props(!optional)] open: Option<SpaceId>) -> Element {
    let texts = use_texts();
    let pocket = use_pocket();
    let mut is_adding = use_signal(|| false);
    let mut leaving = use_signal(|| None::<SpaceId>);
    // The folder that is open, and whether its name is being changed.
    let mut folder = use_signal(|| None::<(ItemId, bool)>);
    let space_menu = use_space_menu(Callback::new(move |id| leaving.set(Some(id))));
    let folder_menu = use_folder_menu(Callback::new(move |id| folder.set(Some((id, true)))));
    let entries = use_view(|world| {
        let entries = world.rail().into_iter();
        let shown = entries.map(|entry| match entry {
            Entry::Space(space) => Shown::Space(ShownSpace::of(world, space)),
            Entry::Folder(folder, spaces) => Shown::Folder(ShownFolder {
                id: folder.id,
                name: folder.name.clone(),
                color: folder.color.clone(),
                is_unread: spaces.iter().any(|space| world.is_space_unread(space)),
                spaces: spaces.iter().map(|space| space.space.id).collect(),
            }),
        });
        shown.collect::<Vec<_>>()
    });
    rsx! {
        nav { class: "w-[60px] flex-shrink-0 glass-strip flex flex-col items-center py-2 gap-1.5 overflow-y-auto no-scrollbar",
            button {
                r#type: "button",
                class: "{BUTTON} bg-surface-elevated text-txt-secondary hover:text-txt-primary hover:bg-accent-primary",
                "aria-label": texts.get("spaces:sidebar.directMessages"),
                onclick: move |_| pocket.show(Root::Conversations),
                Drawn { shape: shapes::CONVERSATIONS, size: 20, line: 1.5 }
            }
            Divider {}
            for entry in entries.unwrap_or_default() {
                match entry {
                    Shown::Space(space) => rsx! {
                        SpaceIcon {
                            key: "space-{space.id}",
                            is_open: open == Some(space.id),
                            space,
                            onmenu: space_menu,
                        }
                    },
                    Shown::Folder(shown) => rsx! {
                        FolderIcon {
                            key: "folder-{shown.id}",
                            is_open: open.is_some_and(|open| shown.spaces.contains(&open)),
                            folder: shown,
                            onopen: move |id| folder.set(Some((id, false))),
                        }
                    },
                }
            }
            Divider {}
            button {
                r#type: "button",
                class: "{BUTTON} bg-surface-elevated text-accent-mint hover:bg-accent-mint/10",
                "aria-label": texts.get("spaces:sidebar.addSpace"),
                onclick: move |_| is_adding.set(true),
                Drawn { shape: shapes::PLUS, size: 20 }
            }
        }
        if is_adding() {
            AddSheet { onclose: move |()| is_adding.set(false) }
        }
        if let Some((id, is_renaming)) = folder() {
            FolderSheet {
                id,
                is_renaming,
                onmenu: folder_menu,
                onrenamed: move |()| folder.set(Some((id, false))),
                onclose: move |()| folder.set(None),
            }
        }
        if let Some(id) = leaving() {
            LeaveSpace { id, onclose: move |()| leaving.set(None) }
        }
    }
}

#[component]
fn Divider() -> Element {
    rsx! {
        div { class: "w-8 h-px bg-border-soft my-0.5 flex-shrink-0 [&+&]:hidden" }
    }
}

/// At the left edge of an icon: longer if it is open, short if something waits there.
#[component]
fn Pill(is_open: bool, is_unread: bool) -> Element {
    let height = match (is_open, is_unread) {
        (true, _) => "h-8",
        (false, true) => "h-2",
        (false, false) => "h-0",
    };
    rsx! {
        div { class: "absolute -left-1 top-1/2 -translate-y-1/2 w-1 flex items-center",
            div { class: "bg-txt-primary rounded-r-full transition-all duration-200 w-full {height}" }
        }
    }
}

const fn ring(is_open: bool) -> &'static str {
    if is_open {
        "rounded-xl ring-2 ring-accent-primary/50"
    } else {
        "hover:rounded-xl"
    }
}

#[component]
fn SpaceIcon(space: ShownSpace, is_open: bool, onmenu: Callback<(SpaceId, MouseEvent)>) -> Element {
    let pocket = use_pocket();
    let id = space.id;
    let icon = rsx! {
        SpacePicture { name: space.name.clone(), icon: space.icon.clone(), class: "text-[15px]" }
    };
    rsx! {
        div { class: "relative flex-shrink-0",
            Pill { is_open, is_unread: space.is_unread }
            button {
                r#type: "button",
                class: "{BUTTON} overflow-hidden {ring(is_open)}",
                style: space.background(),
                "aria-label": "{space.name}",
                "aria-current": if is_open { "page" },
                onclick: move |_| pocket.show_space(id),
                oncontextmenu: move |event| onmenu.call((id, event)),
                {icon}
            }
            Marks { space: space.clone() }
        }
    }
}

/// The picture of a space, or its first letter.
#[component]
pub(super) fn SpacePicture(
    name: String,
    #[props(!optional)] icon: Option<String>,
    class: &'static str,
) -> Element {
    rsx! {
        if let Some(icon) = icon {
            img { class: "w-full h-full object-cover", src: picture_address(&icon), alt: "" }
        } else {
            span { class: "{class} font-bold text-white", {initial(&name)} }
        }
    }
}

#[component]
fn FolderIcon(folder: ShownFolder, is_open: bool, onopen: Callback<ItemId>) -> Element {
    let id = folder.id;
    let color = folder.color.as_deref().unwrap_or("currentColor");
    rsx! {
        div { class: "relative flex-shrink-0",
            Pill { is_open, is_unread: folder.is_unread }
            button {
                r#type: "button",
                class: "{BUTTON} bg-surface-elevated {ring(is_open)}",
                style: "color:{color}",
                "aria-label": folder.name.clone(),
                onclick: move |_| onopen.call(id),
                oncontextmenu: move |event| event.prevent_default(),
                Drawn { shape: shapes::FOLDER, size: 20, line: 1.5 }
            }
        }
    }
}

/// Makes a space, or joins one.
#[component]
fn AddSheet(onclose: Callback<()>) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let can_create = use_can_create();
    let line = move |shape, color: &str, text: &str, window: Window| {
        rsx! {
            button {
                r#type: "button",
                class: "w-full flex items-center gap-3 px-5 py-3 text-left hover:bg-interactive-hover",
                onclick: move |_| {
                    onclose.call(());
                    windows.open(window.clone());
                },
                Drawn { shape, size: 20, line: 1.5, class: "{color}" }
                span { class: "text-sm text-txt-primary", {texts.get(text)} }
            }
        }
    };
    rsx! {
        Sheet { name: texts.get("spaces:sidebar.addSpace"), onclose,
            div { class: "py-2",
                if can_create {
                    {line(shapes::PLUS, "text-accent-mint", "spaces:mobile.addSheet.createSpace", Window::CreateSpace)}
                }
                {line(shapes::JOIN, "text-accent-sky", "spaces:mobile.addSheet.joinSpace", Window::JoinSpace)}
            }
        }
    }
}

#[component]
fn Channels(id: SpaceId) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let mut closed = use_closed_categories(id);
    let mut deleting_category = use_signal(|| None::<CategoryId>);
    let mut deleting = use_signal(|| None::<ConversationId>);
    let mut joining = use_signal(|| None::<ConversationId>);
    let shown = use_view(move |world| {
        let space = world.space(id)?;
        let can_manage = space.my_permissions.contains(Permissions::MANAGE_SPACE);
        Some((ShownChannels::of(world, space), can_manage))
    });
    let Some((shown, can_manage)) = shown.flatten() else {
        return rsx! {};
    };
    let sections = shown.sections.into_iter();
    // What is empty has nothing to show here, not even to those who could fill it.
    let sections: Vec<ShownSection> = sections.filter(|it| !it.channels.is_empty()).collect();
    let is_empty = sections.is_empty();
    rsx! {
        header { class: "h-12 flex items-center gap-2 px-3 border-b border-border-soft flex-shrink-0",
            h1 { class: "flex-1 text-sm font-semibold text-txt-primary truncate", {shown.name} }
            if shown.may.invite {
                button {
                    r#type: "button",
                    class: "w-10 h-10 flex items-center justify-center text-txt-secondary hover:text-txt-primary",
                    "aria-label": texts.get("common:actions.invitePeople"),
                    onclick: move |_| windows.open(Window::Invite(id)),
                    Drawn { shape: shapes::INVITE, size: 20, line: 1.5 }
                }
            }
            if can_manage {
                button {
                    r#type: "button",
                    class: "w-10 h-10 flex items-center justify-center text-txt-secondary hover:text-txt-primary",
                    "aria-label": texts.get("spaces:sidebar.space.settings"),
                    onclick: move |_| windows.open(Window::SpaceSettings(id, SpaceTab::default())),
                    Drawn { shape: shapes::GEAR, size: 20, line: 1.5 }
                }
            }
        }
        div { class: "flex-1 overflow-y-auto px-2 py-2",
            for section in sections {
                div {
                    key: "{section.category.as_ref().map(|it| it.id.to_string()).unwrap_or_default()}",
                    class: if section.category.is_some() { "mt-3" },
                    if let Some(category) = section.category.clone() {
                        CategoryName {
                            space: id,
                            is_closed: closed.read().contains(&category.id),
                            can_manage: shown.may.manage,
                            ontoggle: move |id| closed.toggle(id),
                            ondelete: move |id| deleting_category.set(Some(id)),
                            category,
                        }
                    }
                    if section.category.as_ref().is_none_or(|it| !closed.read().contains(&it.id)) {
                        for channel in section.channels {
                            ChannelRow {
                                key: "{channel.id}",
                                channel,
                                onjoin: move |id| joining.set(Some(id)),
                                ondelete: move |id| deleting.set(Some(id)),
                            }
                        }
                    }
                }
            }
            if is_empty {
                div { class: "flex flex-col items-center justify-center h-32 opacity-80",
                    Mascot { mood: Mood::Idle, class: "w-20 h-20 mb-2" }
                    p { class: "text-txt-tertiary text-sm", {texts.get("spaces:channels.empty")} }
                }
            }
        }
        if let Some(category) = deleting_category() {
            DeleteCategory { id: category, onclose: move |()| deleting_category.set(None) }
        }
        if let Some(channel) = deleting() {
            DeleteChannel { id: channel, onclose: move |()| deleting.set(None) }
        }
        if let Some(channel) = joining() {
            JoinSheet { id: channel, onclose: move |()| joining.set(None) }
        }
    }
}

#[component]
fn CategoryName(
    space: SpaceId,
    category: ShownCategory,
    is_closed: bool,
    can_manage: bool,
    ontoggle: Callback<CategoryId>,
    ondelete: Callback<CategoryId>,
) -> Element {
    let id = category.id;
    let menu = use_category_menu(space, id, Callback::new(move |()| ondelete.call(id)));
    rsx! {
        button {
            r#type: "button",
            class: "flex items-center gap-1 px-1 py-1 touch:min-h-10 w-full text-left",
            "aria-expanded": "{!is_closed}",
            onclick: move |_| ontoggle.call(id),
            oncontextmenu: move |event| {
                if can_manage {
                    menu.call(event);
                }
            },
            Drawn {
                shape: shapes::OPEN,
                size: 12,
                class: if is_closed { "text-txt-tertiary transition-transform" } else { "text-txt-tertiary transition-transform rotate-90" },
            }
            span { class: "text-[11px] font-semibold uppercase tracking-wide text-txt-tertiary truncate",
                {category.name}
            }
        }
    }
}

#[component]
fn ChannelRow(
    channel: ShownChannel,
    onjoin: Callback<ConversationId>,
    ondelete: Callback<ConversationId>,
) -> Element {
    let texts = use_texts();
    let mut place = use_place();
    let menu = use_menu();
    let windows = use_windows();
    let is_here = crate::calls::use_call({
        let id = channel.id;
        move |session| session.room().is_some_and(|room| room.id == id)
    });
    let ShownChannel {
        id,
        space_id: space,
        is_voice,
        is_unread,
        has_settings,
        ..
    } = channel;
    let can_manage = channel.permissions.contains(Permissions::MANAGE_CHANNELS);
    let items = move || {
        let mut items = Vec::new();
        if !is_voice {
            items.push(action(
                texts.get("spaces:notifications.open"),
                parts::shapes::BELL,
                move || windows.open(Window::Notifications(space, Some(id))),
            ));
            items.push(Item::Line);
        }
        if has_settings {
            items.push(action(
                texts.get("spaces:channels.settings"),
                parts::shapes::GEAR,
                move || windows.open(Window::ChannelSettings(space, id)),
            ));
            items.push(Item::Line);
        }
        if can_manage {
            let delete = action(texts.get("spaces:channels.delete"), DELETE, move || {
                ondelete.call(id);
            });
            items.push(delete.danger());
        }
        items
    };
    let colors = if is_here {
        "bg-accent-mint/10 text-accent-mint"
    } else {
        "text-txt-secondary hover:bg-interactive-hover hover:text-txt-primary"
    };
    rsx! {
        button {
            r#type: "button",
            class: "w-full flex items-center gap-2 px-3 py-2 touch:min-h-10 rounded-lg text-left transition-colors {colors}",
            onclick: move |_| {
                if is_voice {
                    onjoin.call(id);
                } else {
                    place.set(Place::Space(space, Some(id)));
                }
            },
            oncontextmenu: move |event| menu.open(&event, items()),
            if is_voice {
                Drawn { shape: shapes::SPEAKER, size: 16, line: 1.5, class: "flex-shrink-0" }
            } else {
                span { class: "text-sm flex-shrink-0 opacity-60", "#" }
            }
            span {
                class: "flex-1 text-sm truncate",
                class: if is_unread { "font-semibold text-txt-primary" },
                {channel.name}
            }
            if channel.is_muted && !is_voice {
                span {
                    role: "img",
                    class: "flex-shrink-0 inline-flex text-txt-tertiary",
                    "aria-label": texts.get("spaces:notifications.mutedIndicator"),
                    Icon { shape: parts::shapes::BELL_OFF, size: 14 }
                }
            }
            if is_unread {
                span { class: "w-2 h-2 rounded-full bg-txt-primary flex-shrink-0" }
            }
        }
        if is_voice {
            GuestsOf { space, channel: id }
        }
    }
}

#[component]
fn DeleteChannel(id: ConversationId, onclose: Callback<()>) -> Element {
    let texts = use_texts();
    let desk = use_desk();
    let layout = use_layout();
    rsx! {
        Confirm {
            title: texts.get("spaces:channels.deleteConfirm.title"),
            label: texts.get("common:actions.delete"),
            onconfirm: move |()| {
                desk.request_and_tell(layout, "spaces:channels.deleted", move |api| async move {
                    api.delete_channel(id).await
                });
                onclose.call(());
            },
            onclose,
            {texts.get("spaces:channels.deleteConfirm.description")}
        }
    }
}
