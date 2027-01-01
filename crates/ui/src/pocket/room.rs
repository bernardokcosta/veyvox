use dioxus::prelude::*;
use veyvox_call::session::Session;
use veyvox_domain::ids::ConversationId;

use super::{
    Step,
    call::{Crossing, use_place_of_call},
    shapes, use_pocket,
};
use crate::{
    account::use_view,
    calls::{
        ConnectionInfo, PocketStage, is_for_the_absent, use_call, use_look, use_next_camera,
        use_people_of_call, use_phone, use_rights,
    },
    games::{GamesButton, use_arcade},
    layers::{Handle, use_layers},
    parts::{Drawn, Icon},
    soundboard::SoundboardButton,
    texts::use_texts,
    windows::{Window, use_windows},
};

const AT_THE_TOP: &str = "w-8 h-8 touch:w-10 touch:h-10 flex-shrink-0 flex items-center justify-center text-txt-secondary hover:text-txt-primary";
/// Up to seven of them share a row, also on a phone that is 320 pixels wide.
const CONTROL: &str = "min-w-0 flex-1 max-w-[44px] h-11 rounded-full flex items-center justify-center transition-colors";
const USUAL: &str = "bg-surface-elevated text-txt-primary hover:bg-interactive-hover";
const OFF: &str = "bg-accent-rose/20 text-accent-rose";
const ON: &str = "bg-accent-mint/20 text-accent-mint";

const fn colors(is_special: bool, special: &'static str) -> &'static str {
    if is_special { special } else { USUAL }
}

/// The call, on the whole screen.
#[component]
pub(super) fn RoomScreen() -> Element {
    let pocket = use_pocket();
    let look = use_look();
    let place = use_place_of_call();
    let is_listener = use_call(Session::is_listener);
    let is_over = use_call(|session| session.room().is_none() && session.ringing().is_none());
    // It ended, here or elsewhere.
    use_effect(use_reactive!(|is_over| {
        if is_over {
            pocket.close(Step::Call);
        }
    }));
    let Some(place) = place else {
        return rsx! {};
    };
    let id = place.id;
    let is_full = (look.is_full)();
    rsx! {
        div {
            "data-theme": "dark",
            class: "theme-dark flex flex-col h-full bg-surface-base",
            if !is_full {
                Top {
                    name: place.name,
                    space: place.space.as_ref().map(|(_, name)| name.clone()),
                    onmembers: place
                        .space
                        .map(|(space, _)| Callback::new(move |()| pocket.open(Step::Members(space)))),
                }
                if is_listener {
                    Listener {}
                }
            }
            PocketStage {}
            if !is_full {
                // Above the bar, or beside it on a phone that is held sideways.
                div { class: "flex-shrink-0 flex flex-col items-center landscape:flex-row landscape:justify-center landscape:px-2",
                    NextCamera {}
                    Controls { id }
                }
            }
        }
    }
}

#[component]
fn Top(
    name: String,
    #[props(!optional)] space: Option<String>,
    /// Shows everybody in the space, unless it is a direct call.
    #[props(!optional)]
    onmembers: Option<Callback<()>>,
) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let pocket = use_pocket();
    let layers = use_layers();
    let people = use_people_of_call();
    let arcade = use_arcade();
    let can_fill = use_memo(move || arcade.can_fill_again())();
    let mut button = use_signal(|| None::<Handle>);
    let mut info = use_signal(|| None::<Handle>);
    let only_pictures = phone.choices().read().only_pictures;
    let count = people.read().len() as u64;
    rsx! {
        header { class: "h-12 flex items-center gap-2 px-3 border-b border-border-soft flex-shrink-0",
            button {
                r#type: "button",
                class: AT_THE_TOP,
                "aria-label": texts.get("voice:mobileCall.collapse"),
                onclick: move |_| {
                    pocket.back();
                },
                Drawn { shape: shapes::DOWN, size: 20 }
            }
            div { class: "flex-1 min-w-0",
                h1 { class: "text-sm font-semibold text-txt-primary truncate", {name} }
                if let Some(space) = space {
                    p { class: "text-[11px] text-txt-tertiary truncate", {space} }
                }
            }
            span { class: "text-xs text-txt-tertiary whitespace-nowrap",
                {texts.count("voice:mobileCall.connectedCount", count)}
            }
            if can_fill {
                button {
                    r#type: "button",
                    class: AT_THE_TOP,
                    "aria-label": texts.get("voice:games.fullscreen"),
                    onclick: move |_| arcade.suspend(false),
                    Drawn { shape: shapes::LARGER, size: 20, line: 1.75 }
                }
            }
            button {
                r#type: "button",
                class: AT_THE_TOP,
                "aria-label": texts.get("voice:controls.connectionInfo"),
                "aria-expanded": "{info.read().is_some()}",
                onmounted: move |event| button.set(Some(Handle(event.data()))),
                onmousedown: move |event| {
                    event.stop_propagation();
                    layers.press_opener(button.peek().as_ref());
                },
                onclick: move |_| {
                    let next = button().filter(|_| info.peek().is_none());
                    info.set(next);
                },
                Icon { shape: shapes::CONNECTION, size: 20 }
            }
            button {
                r#type: "button",
                class: "w-10 h-10 flex-shrink-0 rounded-lg flex items-center justify-center",
                class: if only_pictures { "bg-accent-primary/20 text-txt-primary" } else { "text-txt-secondary hover:text-txt-primary" },
                "aria-label": texts.get("voice:controls.hideNonVideo"),
                "aria-pressed": "{only_pictures}",
                onclick: move |_| phone.choose(|it| it.only_pictures = !it.only_pictures),
                OnlyPictures {}
            }
            if let Some(onmembers) = onmembers {
                button {
                    r#type: "button",
                    class: AT_THE_TOP,
                    "aria-label": texts.get("voice:mobileCall.viewMembers"),
                    onclick: move |_| onmembers.call(()),
                    Drawn { shape: shapes::PEOPLE, size: 20, line: 1.5 }
                }
            }
        }
        if let Some(at) = info() {
            ConnectionInfo { at, onclose: move |()| info.set(None) }
        }
    }
}

/// Nobody hears this client: the microphone may not be used. A browser asks again only when
/// somebody taps something.
#[component]
fn Listener() -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let get = |name: &str| texts.get(&format!("voice:mobileCall.micDenied.{name}"));
    rsx! {
        div { class: "mx-2 mt-2 px-3 py-2.5 rounded-lg bg-accent-amber/10 border border-accent-amber/30 flex items-center gap-3 flex-shrink-0",
            span { class: "text-accent-amber flex-shrink-0",
                Crossing { shape: shapes::MICROPHONE_STAND, is_off: true, size: 20 }
            }
            div { class: "flex-1 min-w-0",
                p { class: "text-[12px] font-medium text-accent-amber", {get("title")} }
                p { class: "text-[11px] text-txt-tertiary leading-tight mt-0.5", {get("description")} }
            }
            button {
                r#type: "button",
                class: "text-[11px] font-medium px-3 py-1.5 touch:min-h-10 rounded-md bg-accent-amber/20 text-accent-amber hover:bg-accent-amber/30 transition-colors flex-shrink-0",
                onclick: move |_| phone.act(Session::retry_microphone),
                {get("allow")}
            }
        }
    }
}

/// Goes from one side of the phone to the other.
#[component]
fn NextCamera() -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let is_on = use_call(Session::is_camera_on);
    let next = use_next_camera(is_on);
    let Some(next) = next.filter(|_| is_on) else {
        return rsx! {};
    };
    rsx! {
        button {
            r#type: "button",
            class: "min-h-[44px] flex-shrink-0 mb-2 landscape:mr-2 px-5 rounded-full bg-surface-elevated text-txt-primary text-sm font-medium flex items-center gap-2 active:scale-95 transition-transform",
            onclick: move |_| {
                let next = next.clone();
                phone.set(|settings| settings.camera = Some(next));
            },
            Drawn { shape: shapes::SWITCH_CAMERA, size: 20, line: 1.5 }
            span { {texts.get("voice:camera.switch")} }
        }
    }
}

#[component]
fn Controls(id: ConversationId) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let windows = use_windows();
    let rights = use_rights();
    // Nobody speaks where people are moved who went away.
    let is_kept_silent = use_view(move |world| is_for_the_absent(world, id)).unwrap_or_default();
    let (is_muted, is_deafened, has_camera, is_sharing) = use_call(|session: &Session| {
        (
            session.is_muted(),
            session.is_deafened(),
            session.is_camera_on(),
            session.is_sharing(),
        )
    });
    let is_silent = is_muted || is_kept_silent;
    let microphone = if is_kept_silent {
        "voice:badges.mutedNoPermission"
    } else if is_muted {
        "voice:controls.unmute"
    } else {
        "voice:controls.mute"
    };
    rsx! {
        div {
            class: "glass-bubble w-[calc(100%_-_1rem)] landscape:w-full landscape:max-w-lg landscape:min-w-0 rounded-2xl px-2 py-2.5",
            style: "margin-bottom:calc(0.5rem + var(--safe-bottom))",
            div { class: "mx-auto max-w-md flex items-center justify-around gap-1",
                button {
                    r#type: "button",
                    disabled: is_kept_silent,
                    class: "{CONTROL} {colors(is_silent, OFF)}",
                    "aria-label": texts.get(microphone),
                    onclick: move |_| {
                        if !is_kept_silent {
                            phone.act(Session::toggle_mute);
                        }
                    },
                    Crossing { shape: shapes::VOICE, is_off: is_silent, size: 20 }
                }
                button {
                    r#type: "button",
                    class: "{CONTROL} {colors(is_deafened, OFF)}",
                    "aria-label": texts
                        .get(
                            if is_deafened { "voice:controls.undeafen" } else { "voice:controls.deafen" },
                        ),
                    onclick: move |_| phone.act(Session::toggle_deafen),
                    Crossing { shape: shapes::SPEAKER, is_off: is_deafened, size: 20 }
                }
                if rights.speaks {
                    button {
                        r#type: "button",
                        class: "{CONTROL} {colors(has_camera, ON)}",
                        "aria-label": texts
                            .get(if has_camera { "voice:camera.turnOff" } else { "voice:camera.turnOn" }),
                        onclick: move |_| phone.act(Session::toggle_camera),
                        Drawn { shape: shapes::CAMERA, size: 20, line: 1.5 }
                    }
                }
                if rights.shares_screen {
                    button {
                        r#type: "button",
                        class: "{CONTROL} {colors(is_sharing, ON)}",
                        "aria-label": texts
                            .get(
                                if is_sharing { "voice:mobileCall.stopSharingScreen" } else { "voice:mobileCall.shareScreen" },
                            ),
                        onclick: move |_| {
                            if is_sharing {
                                phone.act(Session::stop_sharing);
                            } else {
                                windows.open(Window::ShareScreen);
                            }
                        },
                        Drawn { shape: shapes::DESKTOP, size: 20, line: 1.5 }
                    }
                }
                SoundboardButton { class: "{CONTROL} bg-surface-elevated text-txt-primary" }
                GamesButton { class: "{CONTROL} bg-surface-elevated text-txt-primary" }
                button {
                    r#type: "button",
                    class: "{CONTROL} bg-accent-rose text-white hover:bg-accent-rose/80",
                    "aria-label": texts.get("voice:mobileCall.disconnect"),
                    onclick: move |_| phone.act(Session::leave),
                    Drawn { shape: shapes::LEAVE, size: 20 }
                }
            }
        }
    }
}

/// The icon for showing only who shows something.
#[component]
fn OnlyPictures() -> Element {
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
