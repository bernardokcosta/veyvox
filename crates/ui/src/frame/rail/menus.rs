//! What a right click on a space or a folder offers.

use std::rc::Rc;

use dioxus::prelude::*;
use veyvox_client::world::arrangement::{Arrangement, Piece, Side};
use veyvox_domain::ids::{ItemId, SpaceId};
use veyvox_protocol::Visibility;

use super::moving::{Change, use_arrange};
use crate::{
    account::{use_api, use_view},
    desk::use_desk,
    host::use_host,
    layers::{Confirm, Item, action, use_menu},
    layout::use_layout,
    parts::{Tone, shapes, use_toasts},
    place::{Place, use_place},
    texts::{Texts, use_texts},
    windows::{Window, use_windows},
};

const INVITE: &str = "M15 12c2.21 0 4-1.79 4-4s-1.79-4-4-4-4 1.79-4 4 1.79 4 4 4zm-9-2V7H4v3H1v2h3v3h2v-3h3v-2H6zm9 4c-2.67 0-8 1.34-8 4v2h16v-2c0-2.66-5.33-4-8-4z";
pub(crate) const TRANSFER: &str = "M16 13h-3V3h-2v10H8l4 4 4-4zM4 19v2h16v-2H4z";
pub(crate) const LEAVE: &str = "M10.09 15.59L11.5 17l5-5-5-5-1.41 1.41L12.67 11H3v2h9.67l-2.58 2.59zM19 3H5a2 2 0 00-2 2v4h2V5h14v14H5v-4H3v4a2 2 0 002 2h14c1.1 0 2-.9 2-2V5c0-1.1-.9-2-2-2z";
const RENAME: &str = "M3 17.25V21h3.75L17.81 9.94l-3.75-3.75L3 17.25zM20.71 7.04c.39-.39.39-1.02 0-1.41l-2.34-2.34c-.39-.39-1.02-.39-1.41 0l-1.83 1.83 3.75 3.75 1.83-1.83z";
const UNGROUP: &str = "M20 2H8c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h12c1.1 0 2-.9 2-2V4c0-1.1-.9-2-2-2zm0 14H8V4h12v12zM4 6H2v14c0 1.1.9 2 2 2h14v-2H4V6zm12 6V8h-2v4H10v2h4v4h2v-4h4v-2h-4z";

const FOLDER: &str =
    "M10 4H4c-1.1 0-1.99.9-1.99 2L2 18c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V8c0-1.1-.9-2-2-2h-8l-2-2z";
const INTO_FOLDER: &str = "M12 4l-1.41 1.41L16.17 11H4v2h12.17l-5.58 5.59L12 20l8-8z";
const OUT_OF_FOLDER: &str = "M10 9V5l-7 7 7 7v-4.1c5 0 8.5 1.6 11 5.1-1-5-4-10-11-11z";

/// The colours a folder can have, and the keys of their names.
pub(crate) const COLORS: [(&str, &str); 7] = [
    ("#86efac", "common:colors.mint"),
    ("#fbbf93", "common:colors.peach"),
    ("#c4b5fd", "common:colors.lavender"),
    ("#7dd3fc", "common:colors.sky"),
    ("#fcd34d", "common:colors.amber"),
    ("#fda4af", "common:colors.rose"),
    ("#fb7185", "common:colors.coral"),
];

/// Opens the menu of a space. `onleave` is told if somebody wants to leave it.
pub(crate) fn use_space_menu(onleave: Callback<SpaceId>) -> Callback<(SpaceId, MouseEvent)> {
    let texts = use_texts();
    let desk = use_desk();
    let menu = use_menu();
    let windows = use_windows();
    let invite = use_invite();
    let arrange = use_arrange();
    let layout = use_layout();
    use_callback(move |(id, event): (SpaceId, MouseEvent)| {
        let is_owner = desk.known.peek().as_ref().is_some_and(|world| {
            let me = world.me().id;
            let space = world.space(id);
            space.is_some_and(|space| space.space.owner_id == me)
        });
        let mut items = vec![
            action(
                texts.get("common:actions.invitePeople"),
                INVITE,
                move || {
                    invite.call(id);
                },
            ),
            action(
                texts.get("spaces:notifications.open"),
                shapes::BELL,
                move || windows.open(Window::Notifications(id, None)),
            ),
        ];
        if layout.is_pocket() {
            // Nothing can be dragged there.
            let now = desk.known.peek().as_ref().map(Arrangement::of);
            let folders = now.map(|now| folder_items(id, &now, arrange, texts));
            items.splice(1..1, folders.unwrap_or_default());
            items.push(Item::Line);
        }
        items.push(if is_owner {
            action(
                texts.get("spaces:sidebar.space.transferOwnership"),
                TRANSFER,
                move || windows.open(Window::TransferSpace(id)),
            )
        } else {
            action(texts.get("spaces:sidebar.space.leave"), LEAVE, move || {
                onleave.call(id);
            })
            .danger()
        });
        menu.open(&event, items);
    })
}

/// Puts a space into a folder, or takes it out of the one it is in.
fn folder_items(
    id: SpaceId,
    now: &Arrangement,
    arrange: Callback<Change>,
    texts: Texts,
) -> Vec<Item> {
    let name = |key: &str| texts.get(&format!("spaces:sidebar.folder.{key}"));
    let space = Piece::Space(id);
    let change = move |change: fn(&Arrangement, SpaceId) -> Option<Arrangement>| {
        arrange.call(Callback::new(move |now: Arrangement| change(&now, id)));
    };
    if now.folder_of(id).is_some() {
        return vec![action(name("removeFrom"), OUT_OF_FOLDER, move || {
            change(|now, id| {
                let folder = Piece::Folder(now.folder_of(id)?);
                now.moved(Piece::Space(id), Side::After, folder)
            });
        })];
    }
    let mut items = vec![action(name("create"), FOLDER, move || {
        change(Arrangement::put_in_folder);
    })];
    let folders: Vec<Item> = now
        .folders()
        .map(|(folder, called)| {
            let called = called.map_or_else(|| name("unnamed"), ToOwned::to_owned);
            action(called, FOLDER, move || {
                arrange.call(Callback::new(move |now: Arrangement| {
                    now.moved(space, Side::Into, Piece::Folder(folder))
                }));
            })
        })
        .collect();
    if !folders.is_empty() {
        items.push(Item::More {
            label: name("moveTo"),
            icon: Some(INTO_FOLDER),
            items: folders,
        });
    }
    items
}

/// Copies a link that lets others in.
fn use_invite() -> Callback<SpaceId> {
    let texts = use_texts();
    let toasts = use_toasts();
    let api = use_api();
    let desk = use_desk();
    let host = CopyValue::new(use_host());
    use_callback(move |id: SpaceId| {
        let Some(api) = api.peek().clone() else {
            return;
        };
        let is_asked = desk.known.peek().as_ref().is_some_and(|world| {
            let space = world.space(id);
            space.is_some_and(|space| space.space.visibility == Visibility::Request)
        });
        let host = Rc::clone(&host.read());
        desk.spawn(async move {
            match api.invite_code(id).await {
                Ok(code) => {
                    host.copy(api.origin().at(&format!("/join/{code}")).to_string());
                    let text = if is_asked {
                        "spaces:sidebar.space.inviteCopiedRequest"
                    } else {
                        "spaces:sidebar.space.inviteCopied"
                    };
                    toasts.show(Tone::Success, texts.get(text));
                }
                Err(failure) => toasts.warn(texts.failure(&failure)),
            }
        });
    })
}

/// Asks whether somebody really wants to leave a space.
#[component]
pub(crate) fn LeaveSpace(id: SpaceId, onclose: Callback<()>) -> Element {
    let texts = use_texts();
    let name = use_view(move |world| world.space(id).map(|space| space.space.name.clone()));
    let desk = use_desk();
    let mut place = use_place();
    let layout = use_layout();
    let leave = move |()| {
        if place.peek().space() == Some(id) {
            place.set(Place::Home(None));
        }
        let me = desk.known.peek().as_ref().map(|world| world.me().id);
        if let Some(me) = me {
            desk.request_and_tell(layout, "spaces:sidebar.space.left", |api| async move {
                api.remove_member(id, me).await
            });
        }
        onclose.call(());
    };
    let Some(name) = name.flatten() else {
        return rsx! {};
    };
    rsx! {
        Confirm {
            title: texts.fill("spaces:sidebar.space.leaveConfirm.titleNamed", &[("name", &name)]),
            label: texts.get("common:actions.leave"),
            onconfirm: leave,
            onclose,
            {texts.get("spaces:sidebar.space.leaveConfirm.description")}
        }
    }
}

/// A folder whose menu is asked for, and its colour.
pub(crate) type Asked = (ItemId, Option<String>, MouseEvent);

/// Opens the menu of a folder. `onrename` is told if somebody wants to call it something else.
pub(crate) fn use_folder_menu(onrename: Callback<ItemId>) -> Callback<Asked> {
    let texts = use_texts();
    let menu = use_menu();
    let arrange = use_arrange();
    use_callback(move |(id, color, event): Asked| {
        let paint = Callback::new(move |color: Option<String>| {
            arrange.call(Callback::new(move |now: Arrangement| {
                now.colored(id, color.clone())
            }));
        });
        let items = vec![
            action(
                texts.get("spaces:sidebar.folder.rename"),
                RENAME,
                move || onrename.call(id),
            ),
            Item::Own(Rc::new(move |onclose| {
                rsx! {
                    FolderColors {
                        color: color.clone(),
                        onchoose: move |color| {
                            paint.call(color);
                            onclose.call(());
                        },
                    }
                }
            })),
            Item::Line,
            action(
                texts.get("spaces:sidebar.folder.ungroup"),
                UNGROUP,
                move || {
                    arrange.call(Callback::new(move |now: Arrangement| now.ungrouped(id)));
                },
            )
            .danger(),
        ];
        menu.open(&event, items);
    })
}

#[component]
fn FolderColors(
    #[props(!optional)] color: Option<String>,
    onchoose: Callback<Option<String>>,
) -> Element {
    const SHADE: &str = "w-5 h-5 rounded-full border-2 touch:h-8 touch:w-8";
    let texts = use_texts();
    let border = move |is_chosen: bool| {
        if is_chosen {
            "border-tint/40"
        } else {
            "border-transparent"
        }
    };
    rsx! {
        div { class: "px-3 py-1.5",
            p { class: "text-[11px] text-txt-tertiary mb-1.5", {texts.get("spaces:sidebar.folder.color")} }
            div { class: "flex gap-1.5",
                button {
                    r#type: "button",
                    class: "{SHADE} {border(color.is_none())} bg-tint/10",
                    title: texts.get("common:states.default"),
                    onclick: move |_| onchoose.call(None),
                }
                for (shade , name) in COLORS {
                    button {
                        key: "{shade}",
                        r#type: "button",
                        class: "{SHADE} {border(color.as_deref() == Some(shade))}",
                        style: "background:{shade}",
                        title: texts.get(name),
                        onclick: move |_| onchoose.call(Some(shade.to_owned())),
                    }
                }
            }
        }
    }
}
