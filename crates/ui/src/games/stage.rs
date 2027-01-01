use dioxus::prelude::*;

use super::arcade::{IsPlayable, use_arcade};
use crate::{
    account::use_view,
    calls::use_call,
    desk::use_desk,
    layers::{Above, Kind},
    pages::{EngineTrouble, PageView},
    pocket::GameControls,
    texts::use_texts,
};

/// The game that somebody plays, as large as what it is in. What closes it or makes it small
/// is in the game itself.
#[component]
pub(crate) fn GameStage() -> Element {
    let arcade = use_arcade();
    let desk = use_desk();
    let texts = use_texts();
    let IsPlayable(is_playable) = use_context();
    use_effect(move || arcade.present(true));
    use_drop(move || arcade.present(false));

    // Where a browser shows the call.
    let channel = use_call(|session| session.room().map(|room| room.id));
    let channel = use_memo(use_reactive!(|channel| channel));
    let path = use_view(move |world| {
        let (space, channel) = world.channel(channel()?)?;
        Some(format!("/channels/{}/{}", space.id(), channel.id))
    });
    let server = desk
        .account
        .read()
        .as_ref()
        .map(|api| api.origin().to_string());
    let address = server.unwrap_or_default() + &path.flatten().unwrap_or_default();
    let fills_screen = use_memo(move || arcade.fills_screen())();
    let content = rsx! {
        PageView {
            page: arcade.page(),
            title: arcade.title(),
            keeps_keyboard: is_playable,
            has_wheel: true,
        }
        EngineTrouble {
            page: arcade.page(),
            address,
            onretry: move |()| arcade.retry(),
        }
        if arcade.is_outdated() {
            div {
                role: "status",
                class: "absolute inset-0 z-10 flex items-center justify-center p-3 bg-surface-base text-center",
                p { class: "text-sm text-txt-secondary max-w-sm", {texts.get("voice:games.outdated")} }
            }
        }
    };
    if fills_screen {
        return rsx! {
            // Below everything that opens over a game.
            Above { kind: Kind::Drawer, ondismiss: move |()| arcade.suspend(true),
                div { class: "fixed inset-0 z-[14] bg-surface-base", {content} }
                GameControls {}
            }
        };
    }
    rsx! {
        div { class: "flex-1 min-h-0 w-full h-full flex flex-col rounded-xl overflow-hidden bg-surface-base",
            div { class: "flex-1 min-h-0 w-full relative bg-surface-base",
                {content}
            }
        }
    }
}
