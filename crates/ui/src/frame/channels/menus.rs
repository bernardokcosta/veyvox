//! What the name of a space offers, and a right click in the list of its channels.

use dioxus::prelude::*;
use veyvox_domain::ids::{CategoryId, ConversationId, SpaceId};

use crate::{
    desk::use_desk,
    frame::rail::menus::{LEAVE, TRANSFER},
    layers::{Confirm, Item, action, use_menu},
    layout::use_layout,
    parts::shapes,
    texts::use_texts,
    windows::{SpaceTab, Window, use_windows},
};

pub(crate) const DELETE: &str =
    "M6 19c0 1.1.9 2 2 2h8c1.1 0 2-.9 2-2V7H6v12zM19 4h-3.5l-1-1h-5l-1 1H5v2h14V4z";

/// What somebody may do with a space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct May {
    pub(crate) manage: bool,
    pub(crate) invite: bool,
    /// Whether it is theirs. Then they cannot leave it, only give it away.
    pub(crate) own: bool,
}

/// Everything there is to do with a space. `onleave` is told if somebody wants to leave it.
pub(crate) fn use_space_items(
    space: SpaceId,
    may: May,
    onleave: Callback<()>,
) -> Callback<(), Vec<Item>> {
    let texts = use_texts();
    let windows = use_windows();
    let open = move |label: &str, shape, window: Window| {
        action(texts.get(label), shape, move || {
            windows.open(window.clone());
        })
    };
    use_callback(move |()| {
        let mut items = Vec::new();
        if may.manage {
            items.push(open(
                "spaces:channels.add",
                shapes::PLUS,
                Window::AddChannel(space, None),
            ));
        }
        if may.invite {
            items.push(open(
                "common:actions.invitePeople",
                shapes::INVITE,
                Window::Invite(space),
            ));
        }
        items.extend([
            Item::Line,
            open(
                "spaces:sidebar.space.settings",
                shapes::GEAR,
                Window::SpaceSettings(space, SpaceTab::default()),
            ),
            open(
                "spaces:notifications.open",
                shapes::BELL,
                Window::Notifications(space, None),
            ),
            Item::Line,
        ]);
        items.push(if may.own {
            open(
                "spaces:sidebar.space.transferOwnership",
                TRANSFER,
                Window::TransferSpace(space),
            )
        } else {
            action(texts.get("spaces:sidebar.space.leave"), LEAVE, move || {
                onleave.call(());
            })
            .danger()
        });
        items
    })
}

/// The menu of a category. `ondelete` is told if somebody wants it gone.
pub(crate) fn use_category_menu(
    space: SpaceId,
    id: CategoryId,
    ondelete: Callback<()>,
) -> Callback<MouseEvent> {
    let texts = use_texts();
    let menu = use_menu();
    let windows = use_windows();
    use_callback(move |event: MouseEvent| {
        let items: Vec<Item> = vec![
            action(
                texts.get("spaces:channels.categorySettings"),
                shapes::GEAR,
                move || windows.open(Window::CategorySettings(space, id)),
            ),
            action(
                texts.get("spaces:channels.deleteCategory"),
                DELETE,
                move || {
                    ondelete.call(());
                },
            )
            .danger(),
        ];
        menu.open(&event, items);
    })
}

/// The menu of a channel.
pub(super) fn use_channel_menu(space: SpaceId, id: ConversationId) -> Callback<MouseEvent> {
    let texts = use_texts();
    let menu = use_menu();
    let windows = use_windows();
    use_callback(move |event: MouseEvent| {
        let settings = action(
            texts.get("spaces:channels.settings"),
            shapes::GEAR,
            move || windows.open(Window::ChannelSettings(space, id)),
        );
        menu.open(&event, vec![settings]);
    })
}

/// Asks whether a category really is to go.
#[component]
pub(crate) fn DeleteCategory(id: CategoryId, onclose: Callback<()>) -> Element {
    let texts = use_texts();
    let desk = use_desk();
    let layout = use_layout();
    rsx! {
        Confirm {
            title: texts.get("spaces:channels.deleteCategoryConfirm.title"),
            label: texts.get("common:actions.delete"),
            onconfirm: move |()| {
                desk.request_and_tell(layout, "spaces:channels.categoryDeleted", |api| async move {
                    api.delete_category(id).await
                });
                onclose.call(());
            },
            onclose,
            {texts.get("spaces:channels.deleteCategoryConfirm.description")}
        }
    }
}
