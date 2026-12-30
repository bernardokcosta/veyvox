//! Microphone, loudspeaker and camera, and how calls behave around them.

mod camera;
mod sound;

use dioxus::prelude::*;
use veyvox_call::{Receive, engine::Device, settings::MOST_VOLUME};

use self::{
    camera::Camera,
    sound::{Input, Output},
};
use super::page::Page;
use crate::{
    calls::{CLICK_DELAY, percent, use_call, use_phone},
    host::use_host,
    layout::use_layout,
    parts::{Group, Icon, OWN_LINE, Radio, Slider, Toggle},
    settings::use_settings,
    texts::use_texts,
};

const CHEVRON: &str = "M10 6L8.59 7.41 13.17 12l-4.58 4.59L10 18l6-6z";
const TICK: &str = "M9 16.17L4.83 12l-1.42 1.41L9 19 21 7l-1.41-1.41z";
const DELAY_STEP: f64 = 50.0;

const RECEIVE: [(Receive, &str); 3] = [
    (Receive::Normal, "normal"),
    (Receive::Saver, "saver"),
    (Receive::Audio, "audio"),
];

#[component]
pub(super) fn Voice() -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let is_pocket = use_layout().is_pocket();
    use_hook(|| phone.ask_for_devices());
    let settings = use_call(|session| session.settings().clone());
    let choices = phone.choices().read().clone();
    let mut device = use_settings();
    let host = use_host();
    let delay = u64::from(choices.click_delay);
    let get = |key: &str| texts.get(&format!("settings:voice.{key}"));
    rsx! {
        Page { title: get("title"),
            Input {}
            Output {}
            Group { title: get("volume.sectionTitle"),
                div { class: "py-1",
                    Volume {
                        name: get("volume.soundEffects.label"),
                        title_class: "text-sm text-txt-primary",
                        gap: "mb-2",
                        volume: choices.effects_volume,
                        onchange: move |volume| phone.choose(|it| it.effects_volume = volume),
                    }
                }
                Line {
                    label: get("volume.messageSound.label"),
                    hint: get("volume.messageSound.description"),
                    is_on: device.read().every_message_sounds,
                    onchange: move |is_on| {
                        device.write().every_message_sounds = is_on;
                        device.peek().save(&*host);
                    },
                }
            }
            // There is no room for either on a phone.
            if !is_pocket {
                Group { title: get("pip.sectionTitle"),
                    Line {
                        label: get("pip.showOnSwitch.label"),
                        hint: get("pip.showOnSwitch.description"),
                        is_on: choices.floats,
                        onchange: move |is_on| phone.choose(|it| it.floats = is_on),
                    }
                }
                Group { title: get("joinConfirm.sectionTitle"),
                    Line {
                        label: get("joinConfirm.enabled.label"),
                        hint: get("joinConfirm.enabled.description"),
                        is_on: choices.asks_to_join,
                        onchange: move |is_on| phone.choose(|it| it.asks_to_join = is_on),
                    }
                    div {
                        class: "py-2 transition-opacity",
                        class: if !choices.asks_to_join { "opacity-50" },
                        div { class: "flex items-center justify-between mb-1",
                            div { class: "text-sm text-txt-primary", {get("joinConfirm.clickDelay.label")} }
                            div { class: "text-xs text-txt-tertiary tabular-nums", {texts.milliseconds(delay)} }
                        }
                        div { class: "text-xs text-txt-tertiary mb-2", {get("joinConfirm.clickDelay.description")} }
                        div { class: OWN_LINE,
                            Slider {
                                value: f64::from(choices.click_delay),
                                min: f64::from(*CLICK_DELAY.start()),
                                max: f64::from(*CLICK_DELAY.end()),
                                step: DELAY_STEP,
                                name: get("joinConfirm.clickDelay.label"),
                                // It is pale already.
                                class: if choices.asks_to_join { "" } else { "pointer-events-none" },
                                onchange: move |delay| {
                                    phone.choose(|it| {
                                        it.click_delay = percent(delay).clamp(*CLICK_DELAY.start(), *CLICK_DELAY.end());
                                    });
                                },
                            }
                        }
                    }
                }
            }
            Camera {}
            Group { title: get("receiveVideo.sectionTitle"),
                div { role: "radiogroup", "aria-label": get("receiveVideo.sectionTitle"),
                    for (mode , name) in RECEIVE {
                        button {
                            key: "{name}",
                            r#type: "button",
                            class: "w-full flex items-start gap-3 py-2 text-left cursor-pointer",
                            onclick: move |_| phone.set(|it| it.receive = mode),
                            Radio { is_on: settings.receive == mode, class: "mt-0.5" }
                            span { class: "flex-1",
                                span { class: "block text-sm text-txt-primary",
                                    {get(&format!("receiveVideo.{name}.label"))}
                                }
                                span { class: "block text-xs text-txt-tertiary",
                                    {get(&format!("receiveVideo.{name}.description"))}
                                }
                            }
                        }
                    }
                }
            }
            Group { title: get("processing.sectionTitle"),
                Line {
                    label: get("processing.noiseSuppression.label"),
                    hint: get("processing.noiseSuppression.description"),
                    is_on: settings.noise_suppression,
                    onchange: move |is_on| phone.set(|it| it.noise_suppression = is_on),
                }
                Line {
                    label: get("processing.echoCancellation.label"),
                    hint: get("processing.echoCancellation.description"),
                    is_on: settings.echo_cancellation,
                    onchange: move |is_on| phone.set(|it| it.echo_cancellation = is_on),
                }
                Line {
                    label: get("processing.autoGain.label"),
                    hint: get("processing.autoGain.description"),
                    is_on: settings.auto_gain_control,
                    onchange: move |is_on| phone.set(|it| it.auto_gain_control = is_on),
                }
            }
        }
    }
}

/// A switch in a box, with a sentence below its name.
#[component]
fn Line(
    label: String,
    hint: String,
    is_on: bool,
    #[props(default = "py-2")] class: &'static str,
    #[props(default = "text-sm")] label_class: &'static str,
    onchange: Callback<bool>,
) -> Element {
    rsx! {
        div { class: "flex items-center justify-between {class}",
            div { class: "flex-1 min-w-0 mr-4",
                div { class: "{label_class} text-txt-primary", {label.clone()} }
                div { class: "text-xs text-txt-tertiary", {hint} }
            }
            Toggle { is_on, name: label, onchange }
        }
    }
}

/// How loud something is, in percent.
#[component]
fn Volume(
    name: String,
    title_class: &'static str,
    /// How far it is from its line.
    gap: &'static str,
    volume: u16,
    onchange: Callback<u16>,
) -> Element {
    let texts = use_texts();
    rsx! {
        div { class: "flex items-center justify-between {gap}",
            div { class: title_class, {name.clone()} }
            div { class: "text-xs text-txt-tertiary tabular-nums", {texts.percent(u64::from(volume))} }
        }
        div { class: OWN_LINE,
            Slider {
                value: f64::from(volume),
                max: f64::from(MOST_VOLUME),
                name,
                onchange: move |volume| onchange.call(percent(volume)),
            }
        }
    }
}

/// One of several devices. The list is in the page and not over it.
#[component]
fn DeviceList(
    devices: Vec<Device>,
    #[props(!optional)] chosen: Option<String>,
    /// The text for the one that the system or the app chooses.
    usual: String,
    onchange: Callback<Option<String>>,
) -> Element {
    let mut is_open = use_signal(|| false);
    let current = devices
        .iter()
        .find(|device| Some(&device.id) == chosen.as_ref())
        .map_or_else(|| usual.clone(), |device| device.name.clone());
    let mut choose = move |id| {
        onchange.call(id);
        is_open.set(false);
    };
    rsx! {
        div {
            // It closes with a click elsewhere, which takes the focus away.
            onfocusout: move |_| is_open.set(false),
            button {
                r#type: "button",
                "aria-expanded": "{is_open}",
                class: "w-full px-3 py-2 flex items-center justify-between rounded-md bg-surface-base hover:bg-interactive-hover transition-colors touch:min-h-10",
                onclick: move |_| is_open.toggle(),
                span { class: "text-[13px] text-txt-primary truncate text-left", {current} }
                Icon {
                    shape: CHEVRON,
                    size: 16,
                    class: if is_open() { "text-txt-tertiary flex-shrink-0 ml-2 transition-transform rotate-90" } else { "text-txt-tertiary flex-shrink-0 ml-2 transition-transform" },
                }
            }
            if is_open() {
                div {
                    role: "listbox",
                    class: "mt-1 rounded-md bg-surface-base border border-border-hard py-1 max-h-64 overflow-y-auto",
                    // The button keeps the focus, so that the list stays until the click.
                    onmousedown: move |event| event.prevent_default(),
                    DeviceLine {
                        label: usual,
                        is_on: chosen.is_none(),
                        onclick: move |()| choose(None),
                    }
                    for Device { id , name } in devices {
                        DeviceLine {
                            key: "{id}",
                            label: name,
                            is_on: Some(&id) == chosen.as_ref(),
                            onclick: move |()| choose(Some(id.clone())),
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn DeviceLine(label: String, is_on: bool, onclick: Callback<()>) -> Element {
    rsx! {
        button {
            r#type: "button",
            role: "option",
            "aria-selected": "{is_on}",
            class: "w-full px-3 py-2 text-left text-[13px] hover:bg-interactive-hover transition-colors flex items-center gap-2 touch:min-h-10",
            class: if is_on { "text-txt-primary" } else { "text-txt-secondary" },
            onclick: move |_| onclick.call(()),
            if is_on {
                Icon { shape: TICK, size: 16, class: "text-accent-primary flex-shrink-0" }
            }
            span {
                class: "truncate",
                class: if !is_on { "pl-6" },
                {label}
            }
        }
    }
}

/// Devices of the same name can be told from each other, and none has no name.
fn told_apart(devices: Vec<Device>, unnamed: impl Fn(usize) -> String) -> Vec<Device> {
    let names: Vec<_> = devices.iter().map(|device| device.name.clone()).collect();
    let count = |names: &[String], name: &str| names.iter().filter(|it| *it == name).count();
    devices
        .into_iter()
        .enumerate()
        .map(|(index, device)| {
            let name = if device.name.is_empty() {
                unnamed(index + 1)
            } else if count(&names, &device.name) > 1 {
                format!(
                    "{} ({})",
                    device.name,
                    count(&names[..=index], &device.name)
                )
            } else {
                device.name
            };
            Device { name, ..device }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(names: &[&str]) -> Vec<Device> {
        let device = |name: &&str| Device {
            id: (*name).to_owned(),
            name: (*name).to_owned(),
        };
        names.iter().map(device).collect()
    }

    #[test]
    fn devices_of_one_name_are_numbered_and_nameless_ones_get_a_name() {
        let told = told_apart(named(&["Cam", "Other", "", "Cam"]), |number| {
            format!("Camera {number}")
        });

        let names: Vec<_> = told.iter().map(|device| device.name.as_str()).collect();
        assert_eq!(names, ["Cam (1)", "Other", "Camera 3", "Cam (2)"]);
    }
}
