//! What is done with the call, below its tiles.

use dioxus::prelude::*;
use veyvox_call::session::Session;

use super::{
    super::{ShareSettings, use_call, use_look, use_phone, use_rights},
    chrome::Chrome,
    own_view::OwnViewButton,
};
use crate::{
    games::GamesButton,
    layers::{Handle, use_layers},
    parts::{Icon, shapes},
    soundboard::SoundboardButton,
    texts::use_texts,
    windows::{Window, use_windows},
};

const CHAT: &str = "M20 2H4c-1.1 0-1.99.9-1.99 2L2 22l4-4h14c1.1 0 2-.9 2-2V4c0-1.1-.9-2-2-2zM6 9h12v2H6V9zm8 5H6v-2h8v2zm4-6H6V6h12v2z";
pub(super) const FILL: &str =
    "M7 14H5v5h5v-2H7v-3zm-2-4h2V7h3V5H5v5zm12 7h-3v2h5v-5h-2v3zM14 5v2h3v3h2V5h-5z";
pub(super) const FILL_NO_MORE: &str =
    "M5 16h3v3h2v-5H5v2zm3-8H5v2h5V5H8v3zm6 11h2v-3h3v-2h-5v5zm2-11V5h-2v5h5V8h-3z";
const LARGE_CROSS: &str = "M3 3L21 21";

const ROUND: &str = "w-10 h-10 flex items-center justify-center rounded-full transition-colors";
const USUAL: &str =
    "bg-surface-channel text-txt-secondary hover:bg-surface-elevated hover:text-txt-primary";
const GREEN: &str = "bg-surface-channel text-status-online hover:bg-surface-elevated";
const RED: &str = "bg-accent-rose/20 text-txt-danger hover:bg-accent-rose/30";
const AMBER: &str = "bg-accent-amber/20 text-accent-amber cursor-not-allowed";
const PRESSED: &str = "bg-surface-channel text-txt-primary";
const CHOSEN: &str = "bg-accent-primary/20 text-accent-primary hover:bg-accent-primary/30";

#[component]
pub(super) fn Bar() -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let look = use_look();
    let chrome = use_context::<Chrome>();
    let rights = use_rights();
    let mut is_menu_open = use_signal(|| false);
    let (mut has_chat, mut is_full) = (look.has_chat, look.is_full);
    let (is_muted, is_deafened, imposed, has_camera) = use_call(|session: &Session| {
        (
            session.is_muted(),
            session.is_deafened(),
            session.imposed(),
            session.is_camera_on(),
        )
    });
    let only_pictures = phone.choices().read().only_pictures;
    let is_kept_silent = imposed.is_muted || imposed.is_deafened;
    let place = if is_full() {
        let class = if is_menu_open() {
            "opacity-100"
        } else {
            chrome.class()
        };
        format!("bottom-0 h-24 items-end pb-6 transition-opacity {class}")
    } else {
        let class = if is_menu_open() {
            "opacity-100 translate-y-0"
        } else {
            "opacity-0 translate-y-4"
        };
        format!(
            "bottom-6 px-2 {class} group-hover/voice:opacity-100 group-hover/voice:translate-y-0 focus-within:opacity-100 focus-within:translate-y-0 transition-all"
        )
    };
    let microphone = if is_kept_silent {
        if is_muted {
            "voice:controls.spaceMutedSelfMuted"
        } else {
            "voice:badges.spaceMuted"
        }
    } else if is_muted {
        "voice:controls.unmuteShortcut"
    } else {
        "voice:controls.muteShortcut"
    };
    let headphones = if imposed.is_deafened {
        "voice:badges.spaceDeafened"
    } else if is_deafened {
        "voice:controls.undeafenShortcut"
    } else {
        "voice:controls.deafenShortcut"
    };
    let color = |is_imposed: bool, is_off: bool| match (is_imposed, is_off) {
        (true, _) => AMBER,
        (false, true) => RED,
        (false, false) => USUAL,
    };
    let filter = if only_pictures {
        "bg-accent-primary/20 text-txt-primary"
    } else {
        "text-txt-secondary hover:text-txt-primary"
    };
    rsx! {
        div {
            class: "pointer-events-none absolute inset-x-0 z-20 flex justify-center duration-300 ease-out {place}",
            onmousemove: move |_| chrome.hold(),
            div { class: "pointer-events-auto flex flex-wrap items-center justify-center gap-1.5 rounded-[28px] px-3 py-2 glass-bubble",
                Round {
                    color: color(is_kept_silent, is_muted || is_deafened),
                    title: texts.get(microphone),
                    shapes: vec![shapes::MICROPHONE, shapes::MICROPHONE_STAND],
                    is_crossed: is_muted || is_deafened || is_kept_silent,
                    onclick: move |()| phone.act(Session::toggle_mute),
                }
                Round {
                    color: color(imposed.is_deafened, is_deafened),
                    title: texts.get(headphones),
                    shapes: vec![shapes::HEADPHONES],
                    is_crossed: is_deafened || imposed.is_deafened,
                    onclick: move |()| phone.act(Session::toggle_deafen),
                }
                if rights.speaks {
                    Round {
                        color: if has_camera { GREEN } else { USUAL },
                        title: texts
                            .get(
                                if has_camera { "voice:controls.cameraOff" } else { "voice:controls.cameraOn" },
                            ),
                        shapes: vec![shapes::CAMERA],
                        is_crossed: !has_camera,
                        onclick: move |()| phone.act(Session::toggle_camera),
                    }
                }
                if rights.shares_screen {
                    ShareButton { onopen: move |is_open| is_menu_open.set(is_open) }
                }
                SoundboardButton { class: "{ROUND} {USUAL}", onopen: move |is_open| is_menu_open.set(is_open) }
                GamesButton { class: "{ROUND} bg-surface-channel text-txt-secondary hover:text-txt-primary" }
                Divider {}
                Round {
                    color: if has_chat() { PRESSED } else { USUAL },
                    title: texts.get("voice:controls.toggleChat"),
                    shapes: vec![CHAT],
                    onclick: move |()| has_chat.toggle(),
                }
                button {
                    r#type: "button",
                    class: "{ROUND} hover:bg-interactive-hover {filter}",
                    "aria-pressed": "{only_pictures}",
                    title: texts
                        .get(
                            if only_pictures { "voice:controls.showNonVideo" } else { "voice:controls.hideNonVideo" },
                        ),
                    onclick: move |_| phone.choose(|it| it.only_pictures = !it.only_pictures),
                    OnlyPictures {}
                }
                OwnViewButton {
                    class: "{ROUND} {USUAL}",
                    active: "{ROUND} {CHOSEN}",
                    onopen: move |is_open| is_menu_open.set(is_open),
                }
                Round {
                    color: if is_full() { PRESSED } else { USUAL },
                    title: texts
                        .get(
                            if is_full() { "voice:controls.exitFullscreen" } else { "voice:controls.fullscreen" },
                        ),
                    shapes: vec![if is_full() { FILL_NO_MORE } else { FILL }],
                    onclick: move |()| is_full.toggle(),
                }
                Divider {}
                Round {
                    color: "bg-accent-rose hover:bg-accent-rose/80 text-white",
                    title: texts.get("voice:controls.disconnect"),
                    shapes: vec![shapes::HANG_UP],
                    onclick: move |()| phone.act(Session::leave),
                }
            }
        }
    }
}

/// The icon for showing only who shows something.
#[component]
pub(crate) fn OnlyPictures() -> Element {
    rsx! {
        svg {
            width: "20",
            height: "20",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "1.8",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            "aria-hidden": "true",
            rect {
                x: "2.5",
                y: "4.5",
                width: "19",
                height: "15",
                rx: "2",
            }
            path { d: "m10 9 5 3-5 3z", fill: "currentColor" }
        }
    }
}

#[component]
fn Divider() -> Element {
    rsx! {
        div { class: "w-[1px] h-6 bg-tint/10 mx-0.5" }
    }
}

#[component]
fn Round(
    color: &'static str,
    title: String,
    shapes: Vec<&'static str>,
    #[props(default)] is_crossed: bool,
    onclick: Callback<()>,
) -> Element {
    rsx! {
        button {
            r#type: "button",
            class: "{ROUND} {color}",
            title,
            onclick: move |_| onclick.call(()),
            svg {
                width: "20",
                height: "20",
                view_box: "0 0 24 24",
                fill: "currentColor",
                "aria-hidden": "true",
                for shape in shapes {
                    path { d: shape }
                }
                if is_crossed {
                    path {
                        d: LARGE_CROSS,
                        stroke: "currentColor",
                        stroke_width: "2.5",
                        stroke_linecap: "round",
                    }
                }
            }
        }
    }
}

/// Shares a screen, or changes how it is shared.
#[component]
fn ShareButton(onopen: Callback<bool>) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let layers = use_layers();
    let mut button = use_signal(|| None::<Handle>);
    let mut open = use_signal(|| None::<Handle>);
    let is_sharing = use_call(Session::is_sharing);
    let color = if is_sharing { GREEN } else { USUAL };
    let mut show = move |next: Option<Handle>| {
        onopen.call(next.is_some());
        open.set(next);
    };
    // It can end elsewhere: the system has a button for it, too.
    use_effect(use_reactive!(|is_sharing| {
        if !is_sharing && open.peek().is_some() {
            show(None);
        }
    }));
    rsx! {
        button {
            r#type: "button",
            class: "{ROUND} {color}",
            title: texts
                .get(
                    if is_sharing { "voice:controls.shareOptions" } else { "voice:controls.shareScreen" },
                ),
            "aria-haspopup": "dialog",
            "aria-expanded": "{open.read().is_some()}",
            onmounted: move |event| button.set(Some(Handle(event.data()))),
            onmousedown: move |event| {
                if is_sharing {
                    event.stop_propagation();
                    layers.press_opener(button.peek().as_ref());
                }
            },
            onclick: move |_| {
                if is_sharing {
                    let next = button().filter(|_| open.peek().is_none());
                    show(next);
                } else {
                    windows.open(Window::ShareScreen);
                }
            },
            Icon { shape: shapes::SHARE_SCREEN, size: 20 }
        }
        if let Some(at) = open() {
            ShareSettings { at, can_stop: true, onclose: move |()| show(None) }
        }
    }
}
