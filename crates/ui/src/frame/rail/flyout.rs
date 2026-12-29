//! Folders, and the list of spaces that opens next to one.

use dioxus::prelude::*;
use veyvox_client::world::{
    World,
    arrangement::{Arrangement, Piece},
    rail::Entry,
};
use veyvox_domain::ids::{ItemId, SpaceId};

use super::{
    Row,
    hover_card::VoiceCard,
    menus::Asked,
    moving::{Movable, MovableInside, Moving, Spot, use_arrange},
    space::{CallMark, Marks, ShownSpace, SmallSpace},
};
use crate::{
    account::use_view,
    layers::{Align, At, Floating, Handle, Side, focus, use_layers},
    parts::{Tooltip, initial, picture_address},
    place::{Place, use_place},
    texts::use_texts,
};

/// How many spaces a closed folder shows.
const IN_FOLDER: usize = 4;
const DISTANCE: f64 = 12.0;

/// The folder whose list is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Opened {
    pub(super) id: ItemId,
    /// Its name is a field.
    pub(super) is_renaming: bool,
}

/// What a folder shows.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ShownFolder {
    name: Option<String>,
    color: Option<String>,
    spaces: Vec<ShownSpace>,
}

impl ShownFolder {
    fn of(world: &World, id: ItemId) -> Option<Self> {
        world.rail().into_iter().find_map(|entry| match entry {
            Entry::Folder(folder, spaces) if folder.id == id => Some(Self {
                name: folder.name.clone().filter(|name| !name.is_empty()),
                color: folder.color.clone(),
                spaces: spaces
                    .into_iter()
                    .map(|space| ShownSpace::of(world, space))
                    .collect(),
            }),
            _ => None,
        })
    }
}

/// Which folder is where on the page, for the list to be next to it.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Anchors(Signal<Vec<(ItemId, Handle)>>);

impl Anchors {
    pub(super) fn new() -> Self {
        Self(Signal::new(Vec::new()))
    }

    fn put(mut self, id: ItemId, handle: Handle) {
        let mut all = self.0.write();
        all.retain(|(known, _)| *known != id);
        all.push((id, handle));
    }

    pub(super) fn get(self, id: ItemId) -> Option<Handle> {
        let all = self.0.read();
        let found = all.iter().find(|(known, _)| *known == id);
        found.map(|(_, handle)| handle.clone())
    }
}

/// Several spaces in one place. A click opens their list, and another closes it.
#[component]
pub(super) fn FolderButton(
    id: ItemId,
    moving: Moving,
    open: Signal<Option<Opened>>,
    onmenu: Callback<Asked>,
) -> Element {
    let texts = use_texts();
    let place = use_place();
    let layers = use_layers();
    let anchors: Anchors = use_context();
    let hovered = use_signal(|| false);
    let shown = use_view(move |world| ShownFolder::of(world, id));
    let Some(shown) = shown.flatten() else {
        return rsx! {};
    };
    let is_open = open().is_some_and(|opened| opened.id == id);
    let here = place().space();
    let is_active = shown.spaces.iter().any(|space| Some(space.id) == here);
    let count = shown.spaces.len();
    let name = shown.name;
    let name = name.unwrap_or_else(|| texts.count("spaces:sidebar.folder.tooltip", count as u64));
    let corners = if is_active || is_open || hovered() {
        "rounded-[13px]"
    } else {
        "rounded-[16px]"
    };
    // Two digits for each colour, and 30 % of it.
    let border = shown.color.as_ref();
    let border = border.map_or_default(|color| format!("border-color:{color}4d"));
    let color = shown.color;
    rsx! {
        Movable {
            moving,
            piece: Piece::Folder(id),
            onmenu: move |event| onmenu.call((id, color.clone(), event)),
            Row {
                is_active,
                is_unread: shown.spaces.iter().any(|space| space.is_unread),
                hovered,
                Tooltip { text: name.clone(), is_off: is_open,
                    div {
                        class: "relative flex",
                        onmounted: move |event| anchors.put(id, Handle(event.data())),
                        button {
                            r#type: "button",
                            "aria-label": name,
                            "aria-expanded": "{is_open}",
                            // The list would go with the press, and come back with the click.
                            onmousedown: move |event| {
                                event.stop_propagation();
                                moving.press(Spot::Piece(Piece::Folder(id)), &event);
                                layers.press_opener(anchors.get(id).as_ref());
                            },
                            onclick: move |_| {
                                open.set((!is_open).then_some(Opened { id, is_renaming: false }));
                            },
                            div {
                                class: "relative w-10 h-10 flex items-center justify-center overflow-hidden glass-pill [transition:border-radius_0.2s] {corners}",
                                style: border,
                                div { class: "grid grid-cols-2 gap-[2px] w-[28px] h-[28px] relative z-[1]",
                                    for space in shown.spaces.iter().take(IN_FOLDER) {
                                        div { key: "{space.id}", class: "w-[13px] h-[13px]", SmallSpace { space: space.clone() } }
                                    }
                                    for index in count..IN_FOLDER {
                                        div {
                                            key: "{index}",
                                            class: "w-[13px] h-[13px] rounded-[3px] bg-tint/[0.04]",
                                        }
                                    }
                                }
                                if count > IN_FOLDER {
                                    div { class: "absolute bottom-0 right-0 text-[7px] font-bold text-txt-tertiary bg-surface-base rounded-tl-sm px-0.5",
                                        "+{count - IN_FOLDER}"
                                    }
                                }
                            }
                        }
                        if shown.spaces.iter().any(|space| space.is_in_call) {
                            CallMark { label: texts.get("spaces:sidebar.folder.voiceActive") }
                        }
                    }
                }
            }
        }
    }
}

/// The spaces of a folder with their names.
#[component]
pub(super) fn Flyout(
    opened: Opened,
    #[props(!optional)] anchor: Option<Handle>,
    moving: Moving,
    onmenu: Callback<(SpaceId, MouseEvent)>,
    onclose: Callback<()>,
) -> Element {
    let Opened { id, is_renaming } = opened;
    let mut place = use_place();
    let arrange = use_arrange();
    let shown = use_view(move |world| ShownFolder::of(world, id)).flatten();
    let is_gone = shown.is_none();
    use_effect(use_reactive!(|is_gone| {
        if is_gone {
            onclose.call(());
        }
    }));
    let (Some(shown), Some(anchor)) = (shown, anchor) else {
        return rsx! {};
    };
    let here = place().space();
    let rename = move |name: String| {
        arrange.call(Callback::new(move |now: Arrangement| {
            now.renamed(id, &name)
        }));
        onclose.call(());
    };
    rsx! {
        Floating {
            at: At::Element(anchor),
            side: Side::Right,
            align: Align::Center,
            gap: DISTANCE,
            ondismiss: onclose,
            div {
                class: "w-[220px] max-h-[360px] overflow-y-auto scrollbar-thin glass rounded-lg py-1.5 animate-fade-in select-none",
                onmousemove: move |event| moving.follow(&event),
                if is_renaming {
                    NameField { name: shown.name.clone().unwrap_or_default(), onsave: rename }
                } else if let Some(name) = shown.name {
                    div { class: "px-3 pb-1.5 pt-0.5",
                        span { class: "text-[11px] font-semibold uppercase tracking-wider text-txt-tertiary", {name} }
                    }
                }
                for space in shown.spaces {
                    MovableInside { key: "{space.id}", moving, folder: id, space: space.id,
                        VoiceCard { space: space.id, name: space.name.clone(), class: "block",
                            SpaceRow {
                                is_active: here == Some(space.id),
                                space: space.clone(),
                                onopen: move |()| {
                                    place.set(Place::Space(space.id, None));
                                    onclose.call(());
                                },
                                onmenu: move |event| onmenu.call((space.id, event)),
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn SpaceRow(
    space: ShownSpace,
    is_active: bool,
    onopen: Callback<()>,
    onmenu: Callback<MouseEvent>,
) -> Element {
    let color = if is_active {
        "bg-tint/[0.10]"
    } else {
        "hover:bg-tint/[0.06]"
    };
    rsx! {
        button {
            r#type: "button",
            class: "w-[calc(100%-8px)] flex items-center gap-2.5 px-2.5 py-1.5 mx-1 rounded-md transition-colors {color} touch:min-h-10",
            onclick: move |_| onopen.call(()),
            oncontextmenu: move |event| onmenu.call(event),
            div { class: "relative flex-shrink-0",
                Marks { space: space.clone() }
                div {
                    class: "w-8 h-8 rounded-[10px] flex-shrink-0 overflow-hidden flex items-center justify-center",
                    style: space.background(),
                    if let Some(icon) = &space.icon {
                        img {
                            class: "w-full h-full object-cover",
                            src: picture_address(icon),
                            alt: "",
                        }
                    } else {
                        span { class: "text-[13px] font-bold text-white", {initial(&space.name)} }
                    }
                }
            }
            span { class: "text-sm text-txt-primary truncate flex-1 text-left", {space.name.clone()} }
            if space.is_unread && !is_active {
                div { class: "w-2 h-2 rounded-full bg-txt-primary flex-shrink-0" }
            }
        }
    }
}

/// Another name for the folder. Leaving the field keeps it, Escape does not.
#[component]
fn NameField(name: String, onsave: Callback<String>) -> Element {
    let texts = use_texts();
    let mut written = use_signal(|| name);
    let mut is_done = use_signal(|| false);
    let save = use_callback(move |()| {
        if !is_done.replace(true) {
            onsave.call(written.peek().clone());
        }
    });
    rsx! {
        div { class: "px-3 pb-1.5 pt-0.5",
            input {
                class: "input-search w-full px-1.5 py-0.5 text-[11px] font-semibold uppercase tracking-wider text-txt-tertiary",
                "aria-label": texts.get("spaces:sidebar.folder.rename"),
                value: "{written}",
                onmounted: move |event| focus(&event),
                oninput: move |event| written.set(event.value()),
                onblur: move |_| save.call(()),
                onkeydown: move |event| match event.key() {
                    Key::Named(NamedKey::Enter) if !event.is_composing() => save.call(()),
                    Key::Named(NamedKey::Escape) => is_done.set(true),
                    _ => {}
                },
            }
        }
    }
}
