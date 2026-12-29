//! The channels of a space, at the left.

pub(crate) mod menus;
mod moving;

use std::collections::BTreeSet;

use dioxus::prelude::*;
use veyvox_client::world::{
    World,
    channel_order::{CategorySpot, ChannelSpot},
    spaces::JoinedSpace,
};
use veyvox_domain::{
    ids::{CategoryId, ConversationId, SpaceId},
    permissions::Permissions,
};
use veyvox_protocol::{Channel, ChannelKind};

pub(super) use self::moving::{Listed, Target};
use self::{
    menus::{DeleteCategory, May, use_category_menu, use_channel_menu, use_list_menu},
    moving::{Moving, use_moving},
};
use super::{
    conversations::ActiveMark,
    joining::{AskToJoin, use_joining_provider},
    resize::ResizeHandle,
    under::use_under,
    voice::VoiceChannel,
};
use crate::{
    account::use_view,
    host::{now_ms, use_host},
    layers::{Sorted, use_edges, use_row},
    parts::{Icon, shapes},
    place::{Place, use_place},
    settings,
    texts::use_texts,
    windows::{SpaceTab, Window, use_windows},
};

/// What all rows of a list need.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct List {
    space: SpaceId,
    can_manage: bool,
    pub(super) moving: Moving,
}

impl List {
    /// Starts dragging a row, if somebody may order the channels.
    fn press(self, row: Listed, event: &MouseEvent) {
        if self.can_manage {
            self.moving.press(row, event);
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ShownSpace {
    pub(crate) name: String,
    pub(crate) may: May,
    pub(crate) sections: Vec<ShownSection>,
}

impl ShownSpace {
    pub(crate) fn of(world: &World, space: &JoinedSpace) -> Self {
        let may = May {
            manage: space.my_permissions.contains(Permissions::MANAGE_CHANNELS),
            invite: space.my_permissions.contains(Permissions::CREATE_INVITE),
        };
        let sections = space.sections().into_iter();
        let sections = sections.map(|section| ShownSection {
            category: section.category.map(|category| ShownCategory {
                id: category.id,
                name: category.name.clone(),
                is_private: category.is_private,
            }),
            channels: section
                .channels
                .into_iter()
                .map(|channel| ShownChannel::of(world, space, channel))
                .collect(),
        });
        Self {
            name: space.space.name.clone(),
            may,
            // An empty category is only for those who can put a channel in it.
            sections: sections
                .filter(|section| may.manage || !section.channels.is_empty())
                .collect(),
        }
    }
}

/// The channels of a space.
#[component]
pub(super) fn Channels(id: SpaceId) -> Element {
    let texts = use_texts();
    let shown = use_view(move |world| Some(ShownSpace::of(world, world.space(id)?)));
    let Some(shown) = shown.flatten() else {
        return rsx! {};
    };
    rsx! {
        div { class: "flex-1 desktop:w-full relative bg-surface-channel flex flex-col flex-shrink-0 select-none desktop:pl-[72px] border-r border-border-hard",
            ResizeHandle { label: texts.get("spaces:channels.resizeHandle") }
            Header { space: id, name: shown.name, can_invite: shown.may.invite }
            ChannelList { space: id, may: shown.may, sections: shown.sections }
        }
    }
}

/// The name of the space, which opens its settings.
#[component]
fn Header(space: SpaceId, name: String, can_invite: bool) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    rsx! {
        div { class: "h-12 flex items-stretch border-b border-border-hard z-10",
            button {
                r#type: "button",
                class: "flex-1 h-full px-4 flex items-center justify-between hover:bg-interactive-hover transition-colors min-w-0",
                onclick: move |_| windows.open(Window::SpaceSettings(space, SpaceTab::default())),
                div { class: "min-w-0",
                    span { class: "font-bold text-[15px] tracking-[-0.02em] text-txt-primary truncate leading-tight block text-left",
                        {name}
                    }
                }
                Icon {
                    shape: shapes::MENU_DOWN,
                    size: 18,
                    of: 18,
                    class: "text-txt-tertiary flex-shrink-0",
                }
            }
            if can_invite {
                button {
                    r#type: "button",
                    class: "w-10 h-full flex items-center justify-center text-txt-tertiary hover:text-txt-primary hover:bg-interactive-hover transition-all flex-shrink-0",
                    title: texts.get("common:actions.invitePeople"),
                    onclick: move |_| windows.open(Window::Invite(space)),
                    Icon { shape: shapes::INVITE, size: 20 }
                }
            }
        }
    }
}

#[component]
fn ChannelList(space: SpaceId, may: May, sections: Vec<ShownSection>) -> Element {
    let mut closed = use_closed_categories(space);
    let moving = use_moving(space, closed);
    let edges = use_edges(moving);
    let menu = use_list_menu(space, may);
    let mut deleting = use_signal(|| None::<CategoryId>);
    let list = List {
        space,
        can_manage: may.manage,
        moving,
    };
    let has_categories = sections.iter().any(|section| section.category.is_some());
    let joining = use_joining_provider(space);
    let under = use_under();
    rsx! {
        div {
            class: "flex-1 overflow-y-auto pt-3 px-2 no-scrollbar",
            style: "padding-bottom:{under}px",
            onmounted: move |event| edges.call(event),
            onmousemove: move |event| moving.follow(&event),
            oncontextmenu: move |event| menu.call(event),
            for section in sections {
                match section.category {
                    None => rsx! {
                        div { class: "mb-[19px]",
                            if may.manage && !has_categories {
                                div { class: "flex items-center justify-end px-1 mb-1",
                                    NewChannel { space }
                                }
                            }
                            Rows { list, channels: section.channels }
                        }
                    },
                    Some(category) => rsx! {
                        CategoryRows {
                            key: "{category.id}",
                            list,
                            is_closed: closed.read().contains(&category.id),
                            ontoggle: move |id| closed.toggle(id),
                            ondelete: move |id| deleting.set(Some(id)),
                            category,
                            channels: section.channels,
                        }
                    },
                }
            }
            if may.manage {
                NewOnes { space, has_categories }
            }
        }
        Sorted { sorting: moving }
        AskToJoin { joining }
        if let Some(id) = deleting() {
            DeleteCategory { id, onclose: move |()| deleting.set(None) }
        }
    }
}

/// The small plus for a new channel, in a category or in none.
#[component]
fn NewChannel(
    space: SpaceId,
    #[props(default)] category: Option<CategoryId>,
    #[props(default)] class: &'static str,
) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    rsx! {
        button {
            r#type: "button",
            class: "text-txt-tertiary hover:text-txt-primary transition-colors {class} touch-hit",
            title: texts.get("spaces:channels.create"),
            onclick: move |event| {
                // Around it is what opens and closes the category.
                event.stop_propagation();
                windows.open(Window::CreateChannel(space, category));
            },
            Icon { shape: shapes::ADD, size: 16, of: 16 }
        }
    }
}

/// The buttons below all channels.
#[component]
fn NewOnes(space: SpaceId, has_categories: bool) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let button = move |label: &str, window: Window| {
        rsx! {
            button {
                r#type: "button",
                class: "w-full flex items-center gap-1.5 px-[10px] py-1 rounded-[6px] text-txt-faint hover:text-txt-secondary hover:bg-interactive-hover transition-colors touch:min-h-10",
                onclick: move |_| windows.open(window.clone()),
                Icon {
                    shape: shapes::ADD,
                    size: 14,
                    of: 16,
                    class: "flex-shrink-0 opacity-70",
                }
                span { class: "text-[12px]", {texts.get(label)} }
            }
        }
    };
    rsx! {
        div { class: "px-1 mt-4 pt-3 border-t border-tint/[0.06]",
            if has_categories {
                {button("spaces:channels.create", Window::CreateChannel(space, None))}
            }
            {button("spaces:channels.createCategory", Window::CreateCategory(space))}
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ShownSection {
    pub(crate) category: Option<ShownCategory>,
    pub(crate) channels: Vec<ShownChannel>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ShownCategory {
    pub(crate) id: CategoryId,
    pub(crate) name: String,
    is_private: bool,
}

/// What a row shows.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a right or a sign of its own, and any of them can be there"
)]
pub(crate) struct ShownChannel {
    pub(crate) id: ConversationId,
    pub(crate) space_id: SpaceId,
    pub(crate) name: String,
    pub(crate) permissions: Permissions,
    /// Whether there are settings to open.
    pub(crate) has_settings: bool,
    pub(crate) is_voice: bool,
    pub(crate) is_unread: bool,
    pub(crate) is_muted: bool,
}

impl ShownChannel {
    fn of(world: &World, space: &JoinedSpace, channel: &Channel) -> Self {
        let permissions = channel.my_permissions.unwrap_or(space.my_permissions);
        let is_voice = channel.kind == ChannelKind::Voice;
        Self {
            id: channel.id,
            space_id: channel.space_id,
            name: channel.name.clone(),
            permissions,
            has_settings: permissions.contains(Permissions::MANAGE_CHANNELS)
                || !is_voice && permissions.contains(Permissions::MANAGE_WEBHOOKS),
            is_voice,
            is_unread: world.unread().is_unread(channel.id),
            is_muted: world.is_channel_muted(channel.space_id, channel.id, now_ms()),
        }
    }
}

/// The categories of a space whose channels are hidden, which the device remembers.
#[derive(Clone, Copy)]
pub(crate) struct Closed {
    space: SpaceId,
    ids: Signal<BTreeSet<CategoryId>>,
    host: CopyValue<std::rc::Rc<dyn crate::host::Host>>,
}

pub(crate) fn use_closed_categories(space: SpaceId) -> Closed {
    let host = use_host();
    use_hook(|| Closed {
        space,
        ids: Signal::new(settings::load(&*host, &Closed::name(space)).unwrap_or_default()),
        host: CopyValue::new(host),
    })
}

impl Closed {
    fn name(space: SpaceId) -> String {
        format!("closed-categories-{space}")
    }

    pub(crate) fn read(&self) -> ReadableRef<'_, Signal<BTreeSet<CategoryId>>> {
        self.ids.read()
    }

    fn peek(&self) -> ReadableRef<'_, Signal<BTreeSet<CategoryId>>> {
        self.ids.peek()
    }

    pub(crate) fn toggle(&mut self, id: CategoryId) {
        let mut ids = self.ids.write();
        if !ids.remove(&id) {
            ids.insert(id);
        }
        settings::save(&**self.host.read(), &Self::name(self.space), &*ids);
    }
}

#[component]
fn CategoryRows(
    list: List,
    category: ShownCategory,
    channels: Vec<ShownChannel>,
    is_closed: bool,
    ontoggle: EventHandler<CategoryId>,
    ondelete: EventHandler<CategoryId>,
) -> Element {
    let texts = use_texts();
    let id = category.id;
    let row = Listed::Category(id);
    let place = use_row(list.moving, row);
    let menu = use_category_menu(list.space, id, Callback::new(move |()| ondelete.call(id)));
    let target = list.moving.target();
    let is_target = target == Some(Target::Channel(ChannelSpot::Under(id)));
    let has_unread = is_closed && channels.iter().any(|channel| channel.is_unread);
    rsx! {
        div { class: "relative mb-[19px]",
            if target == Some(Target::Category(CategorySpot::Before(id))) {
                DropLine { class: "-top-[10px]" }
            }
            if target == Some(Target::Category(CategorySpot::After(id))) {
                DropLine { class: "-bottom-[10px]" }
            }
            div {
                class: "flex items-center justify-between px-1 mb-1 group cursor-pointer touch:min-h-8",
                class: if list.moving.is_held(row) { "opacity-50" },
                class: if is_target { "ring-1 ring-accent-mint/40 rounded" },
                onmounted: move |event| place.call(event),
                onmousedown: move |event| list.press(row, &event),
                onclick: move |_| ontoggle.call(id),
                oncontextmenu: move |event| {
                    if list.can_manage {
                        menu.call(event);
                    }
                },
                div { class: "flex items-center gap-0.5 text-txt-tertiary hover:text-txt-secondary transition-colors min-w-0",
                    Icon {
                        shape: shapes::COLLAPSE,
                        size: 12,
                        class: if is_closed { "opacity-70 transition-transform flex-shrink-0 -rotate-90" } else { "opacity-70 transition-transform flex-shrink-0 " },
                    }
                    span {
                        class: "text-[11px] font-medium uppercase tracking-[0.06em] truncate",
                        style: "color:rgb(var(--text-category))",
                        {category.name}
                    }
                    if category.is_private {
                        Icon { shape: shapes::LOCK, size: 12, class: "flex-shrink-0" }
                    }
                    if has_unread {
                        div { class: "ml-1 w-1.5 h-1.5 rounded-full bg-accent-rose flex-shrink-0" }
                    }
                }
                if list.can_manage {
                    NewChannel {
                        space: list.space,
                        category: id,
                        class: "opacity-0 touch:opacity-100 group-hover:opacity-100 flex-shrink-0",
                    }
                }
            }
            if !is_closed {
                if channels.is_empty() {
                    div { class: "px-2 py-2 text-[12px] text-txt-tertiary italic opacity-40",
                        {texts.get("spaces:channels.emptyCategory")}
                    }
                } else {
                    Rows { list, channels }
                }
            }
        }
    }
}

/// Where something would go that is dragged.
#[component]
fn DropLine(class: &'static str) -> Element {
    rsx! {
        div { class: "absolute {class} left-2 right-2 h-[2px] bg-accent-mint rounded-full z-10" }
    }
}

#[component]
fn Rows(list: List, channels: Vec<ShownChannel>) -> Element {
    let place = use_place();
    let open = place().conversation();
    rsx! {
        div { class: "space-y-[2px]",
            for channel in channels {
                ChannelRow {
                    key: "{channel.id}",
                    list,
                    is_active: open == Some(channel.id),
                    channel,
                }
            }
        }
    }
}

#[component]
fn ChannelRow(list: List, channel: ShownChannel, is_active: bool) -> Element {
    let id = channel.id;
    let row = Listed::Channel(id);
    let place = use_row(list.moving, row);
    let menu = use_channel_menu(list.space, id);
    let target = list.moving.target();
    let has_settings = channel.has_settings;
    rsx! {
        div {
            class: "relative",
            class: if list.moving.is_held(row) { "opacity-50" },
            onmounted: move |event| place.call(event),
            onmousedown: move |event| list.press(row, &event),
            oncontextmenu: move |event| {
                // Without settings it is the menu of the list.
                if has_settings {
                    menu.call(event);
                }
            },
            if target == Some(Target::Channel(ChannelSpot::Before(id))) {
                DropLine { class: "-top-[1px]" }
            }
            if channel.is_voice {
                VoiceChannel { list, channel }
            } else {
                TextChannel { is_active, channel }
            }
            if target == Some(Target::Channel(ChannelSpot::After(id))) {
                DropLine { class: "-bottom-[1px]" }
            }
        }
    }
}

/// Opens the settings of a channel. Shows when the mouse is on its row, a `group`.
#[component]
pub(super) fn SettingsGear(space: SpaceId, channel: ConversationId) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    rsx! {
        span {
            class: "flex-shrink-0 inline-flex opacity-0 group-hover:opacity-100 text-txt-tertiary hover:text-txt-primary transition-opacity touch-hit touch:hidden",
            title: texts.get("spaces:channels.settings"),
            onclick: move |event| {
                event.stop_propagation();
                windows.open(Window::ChannelSettings(space, channel));
            },
            Icon { shape: shapes::GEAR, size: 16 }
        }
    }
}

#[component]
fn TextChannel(channel: ShownChannel, is_active: bool) -> Element {
    let texts = use_texts();
    let mut place = use_place();
    let is_unread = channel.is_unread && !is_active;
    let colors = if is_active {
        "bg-surface-elevated text-txt-primary"
    } else if is_unread {
        "text-txt-primary hover:bg-interactive-hover"
    } else {
        "text-txt-tertiary hover:text-txt-secondary hover:bg-interactive-hover"
    };
    let weight = if is_unread {
        "font-semibold"
    } else {
        "font-medium"
    };
    rsx! {
        button {
            class: "relative w-full flex items-center gap-1.5 px-[10px] h-8 rounded-[6px] group transition-colors {colors} touch:h-10",
            onclick: move |_| place.set(Place::Space(channel.space_id, Some(channel.id))),
            if is_active {
                ActiveMark {}
            }
            if is_unread {
                div { class: "absolute right-2 top-1/2 -translate-y-1/2 w-2 h-2 rounded-full bg-accent-rose" }
            }
            Icon { shape: shapes::CHANNEL, size: 18, class: "flex-shrink-0 text-txt-tertiary" }
            span { class: "truncate text-[15px] leading-5 tracking-[0.01em] flex-1 text-left {weight}",
                {channel.name}
            }
            if channel.is_muted {
                span {
                    role: "img",
                    class: if is_unread { "flex-shrink-0 inline-flex text-txt-tertiary mr-3" } else { "flex-shrink-0 inline-flex text-txt-tertiary " },
                    title: texts.get("spaces:notifications.mutedIndicator"),
                    Icon { shape: shapes::BELL_OFF, size: 14 }
                }
            }
            if channel.has_settings {
                SettingsGear { space: channel.space_id, channel: channel.id }
            }
        }
    }
}
