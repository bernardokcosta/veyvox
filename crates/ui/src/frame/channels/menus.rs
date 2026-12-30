//! What a right click in the list of channels offers.

use dioxus::prelude::*;
use veyvox_domain::ids::{CategoryId, ConversationId, SpaceId};

use crate::{
    desk::use_desk,
    layers::{Confirm, Item, action, use_menu},
    layout::use_layout,
    parts::shapes,
    texts::use_texts,
    windows::{SpaceTab, Window, use_windows},
};

const NEW_CHANNEL: &str = "M3.75 18.75v-13.5l7.5-3v13.5l-7.5 3zm9-13.5v13.5l7.5-3v-13.5l-7.5 3z";
const NEW_CATEGORY: &str = "M20 6h-8l-2-2H4c-1.1 0-1.99.9-1.99 2L2 18c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V8c0-1.1-.9-2-2-2zm0 12H4V8h16v10z";
pub(crate) const DELETE: &str =
    "M6 19c0 1.1.9 2 2 2h8c1.1 0 2-.9 2-2V7H6v12zM19 4h-3.5l-1-1h-5l-1 1H5v2h14V4z";

/// What somebody may do with the channels of a space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct May {
    pub(crate) manage: bool,
    pub(crate) invite: bool,
}

/// The menu for where nothing else is.
pub(super) fn use_list_menu(space: SpaceId, may: May) -> Callback<MouseEvent> {
    let texts = use_texts();
    let menu = use_menu();
    let windows = use_windows();
    let open = move |label: &str, shape, window: Window| {
        action(texts.get(label), shape, move || {
            windows.open(window.clone());
        })
    };
    use_callback(move |event: MouseEvent| {
        let mut items = Vec::new();
        if may.manage {
            items.extend([
                open(
                    "spaces:channels.create",
                    NEW_CHANNEL,
                    Window::CreateChannel(space, None),
                ),
                open(
                    "spaces:channels.createCategory",
                    NEW_CATEGORY,
                    Window::CreateCategory(space),
                ),
            ]);
        }
        if may.invite {
            items.push(open(
                "common:actions.invitePeople",
                shapes::INVITE,
                Window::Invite(space),
            ));
        }
        items.push(open(
            "spaces:sidebar.space.settings",
            shapes::GEAR,
            Window::SpaceSettings(space, SpaceTab::default()),
        ));
        menu.open(&event, items);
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
