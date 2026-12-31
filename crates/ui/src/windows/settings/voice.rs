//! Microphone, loudspeaker and camera, and how calls behave around them.

mod camera;
mod sound;

use dioxus::prelude::*;
use veyvox_call::{Receive, engine::Device, settings::MOST_VOLUME};

use self::{
    camera::Camera,
    sound::{Input, Output},
};
use super::page::{Page, Switch};
use crate::{
    calls::{CLICK_DELAY, percent, use_call, use_phone},
    host::use_host,
    layout::use_layout,
    parts::{Group, OWN_LINE, Radio, Select, Slider},
    settings::use_settings,
    texts::use_texts,
};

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
                div { class: "space-y-4",
                div {
                    Volume {
                        name: get("volume.soundEffects.label"),
                        volume: choices.effects_volume,
                        onchange: move |volume| phone.choose(|it| it.effects_volume = volume),
                    }
                }
                Switch {
                    label: get("volume.messageSound.label"),
                    hint: get("volume.messageSound.description"),
                    is_on: device.read().every_message_sounds,
                    onchange: move |is_on| {
                        device.write().every_message_sounds = is_on;
                        device.peek().save(&*host);
                    },
                }
                }
            }
            // There is no room for either on a phone.
            if !is_pocket {
                Group { title: get("pip.sectionTitle"),
                    Switch {
                        label: get("pip.showOnSwitch.label"),
                        hint: get("pip.showOnSwitch.description"),
                        is_on: choices.floats,
                        onchange: move |is_on| phone.choose(|it| it.floats = is_on),
                    }
                }
                Group { title: get("joinConfirm.sectionTitle"),
                    div { class: "space-y-4",
                    Switch {
                        label: get("joinConfirm.enabled.label"),
                        hint: get("joinConfirm.enabled.description"),
                        is_on: choices.asks_to_join,
                        onchange: move |is_on| phone.choose(|it| it.asks_to_join = is_on),
                    }
                    div {
                        class: "transition-opacity",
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
                div { class: "space-y-4",
                Switch {
                    label: get("processing.noiseSuppression.label"),
                    hint: get("processing.noiseSuppression.description"),
                    is_on: settings.noise_suppression,
                    onchange: move |is_on| phone.set(|it| it.noise_suppression = is_on),
                }
                Switch {
                    label: get("processing.echoCancellation.label"),
                    hint: get("processing.echoCancellation.description"),
                    is_on: settings.echo_cancellation,
                    onchange: move |is_on| phone.set(|it| it.echo_cancellation = is_on),
                }
                Switch {
                    label: get("processing.autoGain.label"),
                    hint: get("processing.autoGain.description"),
                    is_on: settings.auto_gain_control,
                    onchange: move |is_on| phone.set(|it| it.auto_gain_control = is_on),
                }
                }
            }
        }
    }
}

/// How loud something is, in percent.
#[component]
fn Volume(name: String, volume: u16, onchange: Callback<u16>) -> Element {
    let texts = use_texts();
    rsx! {
        div { class: "flex items-center justify-between mb-1.5",
            div { class: "text-sm text-txt-primary", {name.clone()} }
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

/// One of several devices.
#[component]
fn DeviceList(
    devices: Vec<Device>,
    #[props(!optional)] chosen: Option<String>,
    /// The text for the one that the system or the app chooses.
    usual: String,
    /// What it is a list of.
    name: String,
    onchange: Callback<Option<String>>,
) -> Element {
    // One that is not plugged in now is not in the list, and the usual one is used.
    let value = chosen.filter(|id| devices.iter().any(|device| device.id == *id));
    let devices = devices.into_iter().map(|it| (Some(it.id), it.name));
    rsx! {
        Select {
            value,
            choices: std::iter::once((None, usual)).chain(devices).collect::<Vec<_>>(),
            name,
            onchange,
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
