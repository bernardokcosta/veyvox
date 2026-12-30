//! The own account, below the lists, with the call that goes on.

mod call;
mod devices;

use dioxus::prelude::*;
use veyvox_call::session::Session;

use self::{
    call::OwnCall,
    devices::{DevicePanel, Ear},
};
use super::own_card::OwnCard;
use crate::{
    account::use_view,
    calls::{use_call, use_phone, use_rights},
    layers::{Handle, use_layers},
    parts::{Avatar, Crossed, Face, Icon, shapes},
    texts::use_texts,
    windows::{SettingsTab, Window, use_windows},
};

/// The own account, floating over the lists.
#[component]
pub(super) fn OwnArea(
    width: u16,
    /// How high it is, whenever that changes.
    onheight: Callback<f64>,
) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let layers = use_layers();
    let mut picture = use_signal(|| None::<Handle>);
    let mut card = use_signal(|| None::<Handle>);
    let phone = use_phone();
    let rights = use_rights();
    let Area(mut bar) = use_context_provider(|| Area(Signal::new(None)));
    let (is_muted, is_deafened, imposed) =
        use_call(|session| (session.is_muted(), session.is_deafened(), session.imposed()));
    let me = use_view(|world| {
        let me = world.me();
        let face = Face {
            id: me.id,
            name: me.shown_name().to_owned(),
            picture: me.avatar.clone(),
            color: me.avatar_color.clone(),
        };
        (face, me.username.clone(), Some(me.status))
    });
    let Some((face, username, status)) = me else {
        return rsx! {};
    };

    let color = |is_imposed: bool, is_off: bool| {
        if is_imposed {
            "text-accent-amber cursor-not-allowed"
        } else if is_off {
            "text-txt-danger"
        } else {
            "text-txt-tertiary hover:text-txt-primary"
        }
    };
    // Whoever may not speak is muted by nobody in particular.
    let is_listener = imposed.is_muted && !rights.speaks;
    let is_silenced = imposed.is_muted || imposed.is_deafened;
    let title = |name: &str| texts.get(&format!("spaces:sidebar.userArea.{name}"));
    let button = "w-8 h-8 flex items-center justify-center hover:bg-interactive-hover transition-colors touch:w-9 touch:h-10";
    rsx! {
        div {
            class: "fixed z-[105] bottom-[10px] left-[10px]",
            style: "width:{width}px",
            onresize: move |event| {
                if let Ok(size) = event.get_border_box_size() {
                    onheight.call(size.height);
                }
            },
            div { class: "glass-bubble rounded-[14px]",
                OwnCall {}
                div {
                    class: "h-[52px] px-2 flex items-center select-none",
                    onmounted: move |event| bar.set(Some(Handle(event.data()))),
                    button {
                        r#type: "button",
                        class: "p-1 hover:bg-interactive-hover rounded-[4px] flex items-center gap-2 flex-1 min-w-0 cursor-pointer transition-colors group text-left",
                        "aria-haspopup": "dialog",
                        "aria-expanded": "{card.read().is_some()}",
                        onmousedown: move |event| {
                            event.stop_propagation();
                            layers.press_opener(picture.peek().as_ref());
                        },
                        onclick: move |_| {
                            let next = picture().filter(|_| card.peek().is_none());
                            card.set(next);
                        },
                        // The card is next to the picture, wherever the press was.
                        div {
                            class: "flex flex-shrink-0",
                            onmounted: move |event| picture.set(Some(Handle(event.data()))),
                            Avatar {
                                picture: face.picture,
                                name: face.name.clone(),
                                id: face.id.to_string(),
                                color: face.color,
                                size: 34,
                                status,
                            }
                        }
                        div { class: "flex-1 min-w-0",
                            div { class: "text-[13.5px] font-semibold text-txt-primary truncate leading-tight",
                                {face.name}
                            }
                            div { class: "text-[11px] text-txt-tertiary group-hover:text-txt-secondary truncate leading-tight transition-colors", "@{username}" }
                        }
                    }
                    div { class: "flex items-center flex-shrink-0",
                        button {
                            r#type: "button",
                            class: "{button} rounded-l-[4px] {color(is_silenced, is_muted || is_deafened)}",
                            title: title(
                                if is_listener {
                                    "permissionMuted"
                                } else if is_silenced {
                                    "spaceMuted"
                                } else if is_muted {
                                    "unmute"
                                } else {
                                    "mute"
                                },
                            ),
                            onclick: move |_| phone.act(Session::toggle_mute),
                            Crossed {
                                shapes: vec![shapes::MICROPHONE, shapes::MICROPHONE_STAND],
                                is_off: is_muted || is_deafened || is_silenced,
                            }
                        }
                        DeviceButton { ear: Ear::Input, width }
                        button {
                            r#type: "button",
                            class: "{button} rounded-l-[4px] {color(imposed.is_deafened, is_deafened)}",
                            title: title(
                                if imposed.is_deafened {
                                    "spaceDeafened"
                                } else if is_deafened {
                                    "undeafen"
                                } else {
                                    "deafen"
                                },
                            ),
                            onclick: move |_| phone.act(Session::toggle_deafen),
                            Crossed {
                                shapes: vec![shapes::HEADPHONES],
                                is_off: is_deafened || imposed.is_deafened,
                            }
                        }
                        DeviceButton { ear: Ear::Output, width }
                        button {
                            r#type: "button",
                            class: "{button} rounded-[4px] text-txt-tertiary hover:text-txt-primary",
                            title: texts.get("common:labels.settings"),
                            onclick: move |_| windows.open(Window::Settings(SettingsTab::Account)),
                            Icon { shape: shapes::GEAR, size: 20 }
                        }
                    }
                }
            }
        }
        if let Some(at) = card() {
            OwnCard { at, onclose: move |()| card.set(None) }
        }
    }
}

/// Opens what is chosen of a device, over the whole area.
#[component]
fn DeviceButton(ear: Ear, width: u16) -> Element {
    let texts = use_texts();
    let layers = use_layers();
    let Area(area) = use_context();
    let mut open = use_signal(|| None::<Handle>);
    let is_open = open.read().is_some();
    rsx! {
        button {
            r#type: "button",
            "aria-haspopup": "dialog",
            "aria-expanded": "{is_open}",
            class: "w-[18px] h-8 flex items-center justify-center hover:bg-interactive-hover rounded-r-[4px] transition-colors touch:h-10 touch:w-6",
            class: if is_open { "text-txt-primary bg-interactive-hover" } else { "text-txt-tertiary hover:text-txt-primary" },
            title: texts.get(ear.button_title()),
            onmousedown: move |event| {
                event.stop_propagation();
                layers.press_opener(open.peek().as_ref());
            },
            onclick: move |_| {
                let next = area().filter(|_| open.peek().is_none());
                open.set(next);
            },
            Icon {
                shape: shapes::CHEVRON_DOWN,
                size: 10,
                class: if is_open { "transition-transform rotate-180" } else { "transition-transform" },
            }
        }
        if let Some(at) = open() {
            DevicePanel { ear, at, width, onclose: move |()| open.set(None) }
        }
    }
}

/// The bar with the own account, which the panels stand on.
#[derive(Clone, Copy)]
struct Area(Signal<Option<Handle>>);
