//! The call that goes on, over the own area: how it does, and what is done with it.

use dioxus::prelude::*;
use veyvox_call::session::{Connection, Room, Session, Trouble};

use crate::{
    account::use_view,
    calls::{ConnectionInfo, ShareSettings, quality_color, use_call, use_phone, use_rights},
    games::GamesButton,
    layers::{Handle, use_layers},
    parts::{Crossed, Icon, shapes},
    soundboard::SoundboardButton,
    texts::use_texts,
    windows::{Window, use_windows},
};

const WAVES: &str = "M1 9l2 2c4.97-4.97 13.03-4.97 18 0l2-2C16.93 2.93 7.08 2.93 1 9zm8 8l3 3 3-3c-1.65-1.66-4.34-1.66-6 0zm-4-4l2 2c2.76-2.76 7.24-2.76 10 0l2-2C15.14 9.14 8.87 9.14 5 13z";
const BUTTON: &str = "flex-1 h-[34px] flex items-center justify-center rounded-[4px] transition-colors bg-surface-base hover:bg-surface-channel";

/// How the call does, in one word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Connecting,
    Connected,
    Reconnecting,
    Broken(Trouble),
}

impl State {
    fn of(session: &Session) -> Self {
        match (session.trouble(), session.connection()) {
            (Some(trouble), _) => Self::Broken(trouble),
            (None, Connection::Connected) => Self::Connected,
            (None, Connection::Reconnecting) => Self::Reconnecting,
            (None, Connection::None | Connection::Connecting) => Self::Connecting,
        }
    }

    const fn text(self) -> &'static str {
        match self {
            Self::Connecting => "voice:status.connecting",
            Self::Connected => "voice:status.connected",
            Self::Reconnecting => "voice:status.reconnecting",
            Self::Broken(Trouble::Lost) => "voice:status.disconnected",
            Self::Broken(Trouble::NotJoined) => "voice:status.connectionFailed",
        }
    }

    /// The colours of the text, and behind the icon.
    const fn colors(self) -> (&'static str, &'static str) {
        match self {
            Self::Connected => ("text-status-online", "bg-status-online/20"),
            Self::Connecting | Self::Reconnecting => ("text-status-idle", "bg-status-idle/20"),
            Self::Broken(_) => ("text-txt-danger", "bg-accent-rose/20"),
        }
    }
}

/// Nothing without a call.
#[component]
pub(super) fn OwnCall() -> Element {
    let room = use_call(Session::room);
    rsx! {
        if let Some(room) = room {
            Status { room }
            Buttons { room }
            div { class: "mx-3 border-t border-tint/[0.06]" }
        }
    }
}

#[component]
fn Status(room: ReadSignal<Room>) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let layers = use_layers();
    let mut icon = use_signal(|| None::<Handle>);
    let mut open = use_signal(|| None::<Handle>);
    let state = use_call(State::of);
    let quality = use_call(quality_color);
    let isolates = use_call(|session| session.settings().noise_suppression);
    let channel = use_view(move |world| {
        let (_, channel) = world.channel(room().id)?;
        Some(channel.name.clone())
    });
    let detail = match state {
        State::Broken(Trouble::Lost) => texts.get("voice:status.connectionLost"),
        State::Broken(Trouble::NotJoined) => texts.get("voice:status.connectionFailed"),
        _ => channel.flatten().unwrap_or_else(|| {
            texts.get(if room().is_direct {
                "voice:status.dmCall"
            } else {
                "voice:status.voiceChannel"
            })
        }),
    };
    let (color, behind) = state.colors();
    let label = texts.get(state.text());
    rsx! {
        div { class: "relative flex items-center gap-2 px-3 pt-3 pb-1 select-none",
            button {
                r#type: "button",
                class: "w-8 h-8 rounded-lg {behind} flex items-center justify-center flex-shrink-0 hover:brightness-125 transition-all touch:h-10 touch:w-10",
                title: texts.get("voice:controls.connectionInfo"),
                "aria-haspopup": "dialog",
                "aria-expanded": "{open.read().is_some()}",
                onmounted: move |event| icon.set(Some(Handle(event.data()))),
                onmousedown: move |event| {
                    event.stop_propagation();
                    layers.press_opener(icon.peek().as_ref());
                },
                onclick: move |_| {
                    let next = icon().filter(|_| open.peek().is_none());
                    open.set(next);
                },
                Icon { shape: WAVES, size: 20, class: quality.unwrap_or(color) }
            }
            div { class: "min-w-0 flex-1",
                div {
                    title: "{label}",
                    role: "status",
                    class: "truncate text-[13px] font-semibold leading-[18px] {color}",
                    "{label}"
                }
                div {
                    title: "{detail}",
                    class: "text-[12px] text-txt-tertiary truncate leading-[16px]",
                    "{detail}"
                }
            }
            div { class: "flex items-center gap-2 flex-shrink-0",
                if matches!(state, State::Broken(_)) {
                    button {
                        r#type: "button",
                        class: "px-2 h-7 text-[12px] text-accent-primary hover:bg-interactive-hover rounded touch:h-10",
                        onclick: move |_| phone.act(Session::retry),
                        {texts.get("voice:status.retry")}
                    }
                }
                IsolationButton { is_on: isolates }
                button {
                    r#type: "button",
                    class: "w-7 h-7 flex items-center justify-center text-txt-tertiary hover:text-txt-primary transition-colors rounded-lg touch-hit",
                    title: texts.get("voice:controls.disconnect"),
                    onclick: move |_| phone.act(Session::leave),
                    Icon { shape: shapes::HANG_UP, size: 18 }
                }
            }
        }
        if let Some(at) = open() {
            ConnectionInfo { at, onclose: move |()| open.set(None) }
        }
    }
}

/// Takes out of the voice what is none.
#[component]
fn IsolationButton(is_on: bool) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let label = texts.get(if is_on {
        "voice:controls.noiseSuppressionOff"
    } else {
        "voice:controls.noiseSuppressionOn"
    });
    let hint = texts.get("voice:controls.audioTreatmentHint");
    rsx! {
        button {
            r#type: "button",
            "aria-pressed": "{is_on}",
            "aria-label": label.clone(),
            title: "{label}\n{hint}",
            class: "w-7 h-7 flex items-center justify-center shrink-0 rounded-lg transition-colors touch:h-10 touch:w-10 touch-hit",
            class: if is_on { "text-accent-mint bg-accent-mint/10 hover:bg-accent-mint/20" } else { "text-txt-tertiary hover:text-txt-primary hover:bg-interactive-hover" },
            onclick: move |_| {
                phone.set(|settings| settings.noise_suppression = !settings.noise_suppression);
            },
            svg {
                width: "18",
                height: "18",
                view_box: "0 0 24 24",
                fill: "none",
                stroke: "currentColor",
                stroke_width: "1.7",
                stroke_linecap: "round",
                "aria-hidden": "true",
                rect {
                    x: "8",
                    y: "4",
                    width: "6",
                    height: "11",
                    rx: "3",
                    fill: "currentColor",
                    stroke: "none",
                }
                path { d: "M5 11v1a6 6 0 0012 0v-1M11 18v3M8 21h6" }
                path {
                    d: "M19 2l.9 2.1L22 5l-2.1.9L19 8l-.9-2.1L16 5l2.1-.9Z",
                    fill: "currentColor",
                    stroke: "none",
                }
            }
        }
    }
}

#[component]
fn Buttons(room: Room) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let windows = use_windows();
    let layers = use_layers();
    let mut share = use_signal(|| None::<Handle>);
    let mut open = use_signal(|| None::<Handle>);
    let rights = use_rights();
    let (has_camera, is_sharing) =
        use_call(|session| (session.is_camera_on(), session.is_sharing()));
    let color = |is_on: bool| {
        if is_on {
            "text-status-online"
        } else {
            "text-txt-tertiary hover:text-txt-secondary"
        }
    };
    rsx! {
        div { class: "relative flex items-center gap-1 px-3 pb-2 pt-1",
            if rights.speaks {
                button {
                    r#type: "button",
                    class: "{BUTTON} {color(has_camera)}",
                    title: texts.get(if has_camera { "voice:controls.cameraOff" } else { "voice:controls.cameraOn" }),
                    onclick: move |_| phone.act(Session::toggle_camera),
                    Crossed { shapes: vec![shapes::CAMERA], is_off: !has_camera }
                }
            }
            if rights.shares_screen {
                button {
                    r#type: "button",
                    class: "{BUTTON} {color(is_sharing)}",
                    title: texts.get(if is_sharing { "voice:controls.shareOptions" } else { "voice:controls.shareScreen" }),
                    "aria-haspopup": "dialog",
                    "aria-expanded": "{open.read().is_some()}",
                    onmounted: move |event| share.set(Some(Handle(event.data()))),
                    onmousedown: move |event| {
                        if is_sharing {
                            event.stop_propagation();
                            layers.press_opener(share.peek().as_ref());
                        }
                    },
                    onclick: move |_| {
                        if is_sharing {
                            let next = share().filter(|_| open.peek().is_none());
                            open.set(next);
                        } else {
                            windows.open(Window::ShareScreen);
                        }
                    },
                    Icon { shape: shapes::SHARE_SCREEN, size: 20 }
                }
            }
            SoundboardButton { class: "{BUTTON} text-txt-tertiary hover:text-txt-secondary" }
            GamesButton { class: "{BUTTON} text-txt-tertiary hover:text-txt-secondary" }
        }
        if let Some(at) = open() {
            ShareSettings { at, can_stop: true, onclose: move |()| open.set(None) }
        }
    }
}
