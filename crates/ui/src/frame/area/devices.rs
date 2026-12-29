//! What is chosen of the microphone and the speakers without opening the settings.

use dioxus::prelude::*;
use veyvox_call::{
    engine::{Device, Leave},
    settings::MOST_VOLUME,
};

use crate::{
    calls::{Phone, percent, use_call, use_phone},
    layers::{Align, At, Floating, Handle, Side},
    parts::{Icon, OWN_LINE, Slider, shapes},
    texts::use_texts,
    windows::{SettingsTab, Window, use_windows},
};

const CHEVRON: &str = "M10 6L8.59 7.41 13.17 12l-4.58 4.59L10 18l6-6z";
const TICK: &str = "M9 16.17L4.83 12l-1.42 1.41L9 19 21 7l-1.41-1.41z";
/// How many pieces show how loud the microphone is.
const BARS: u8 = 20;
/// Louder than this fills all of them, and quieter than that none.
const LOUD: f32 = -10.0;
const QUIET: f32 = -60.0;

/// One of the two devices for sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Ear {
    Input,
    Output,
}

impl Ear {
    const fn title(self) -> &'static str {
        match self {
            Self::Input => "spaces:sidebar.userArea.inputDevice",
            Self::Output => "spaces:sidebar.userArea.outputDevice",
        }
    }

    const fn permission(self) -> &'static str {
        match self {
            Self::Input => "spaces:sidebar.userArea.microphonePermission",
            Self::Output => "spaces:sidebar.userArea.audioPermission",
        }
    }

    const fn volume_title(self) -> &'static str {
        match self {
            Self::Input => "spaces:sidebar.userArea.inputVolume",
            Self::Output => "spaces:sidebar.userArea.outputVolume",
        }
    }

    pub(super) const fn button_title(self) -> &'static str {
        match self {
            Self::Input => "spaces:sidebar.userArea.inputDevices",
            Self::Output => "spaces:sidebar.userArea.outputDevices",
        }
    }

    fn choose(self, phone: &Phone, id: Option<String>) {
        phone.set(|settings| match self {
            Self::Input => settings.microphone = id,
            Self::Output => settings.speakers = id,
        });
    }

    fn turn(self, phone: &Phone, volume: u16) {
        phone.set(|settings| match self {
            Self::Input => settings.input_volume = volume,
            Self::Output => settings.output_volume = volume,
        });
    }
}

/// Over the own area, as wide as it is.
#[component]
pub(super) fn DevicePanel(ear: Ear, at: Handle, width: u16, onclose: Callback<()>) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let phone = use_phone();
    let mut is_choosing = use_signal(|| false);
    use_hook(|| phone.ask_for_devices());
    let (chosen, volume) = use_call(move |session| {
        let settings = session.settings();
        match ear {
            Ear::Input => (settings.microphone.clone(), settings.input_volume),
            Ear::Output => (settings.speakers.clone(), settings.output_volume),
        }
    });
    let devices = phone.devices().read().clone();
    let is_allowed = devices.microphone_leave == Leave::Given;
    let devices = match ear {
        Ear::Input => devices.microphones,
        Ear::Output => devices.speakers,
    };
    let usual = texts.get("spaces:sidebar.userArea.systemDefault");
    let current = devices
        .iter()
        .find(|device| Some(&device.id) == chosen.as_ref())
        .map_or_else(|| usual.clone(), |device| device.name.clone());
    rsx! {
        Floating {
            at: At::Element(at),
            side: Side::Above,
            align: Align::Start,
            gap: 0.0,
            ondismiss: onclose,
            div {
                role: "dialog",
                "aria-label": texts.get(ear.button_title()),
                class: "bg-surface-channel rounded-t-lg shadow-lg border-t border-x border-border-hard",
                style: "width:{width}px",
                button {
                    r#type: "button",
                    "aria-expanded": "{is_choosing}",
                    class: "w-full px-4 py-3 flex items-center justify-between hover:bg-interactive-hover transition-colors",
                    onclick: move |_| is_choosing.toggle(),
                    div { class: "min-w-0 flex-1 text-left",
                        div { class: "text-[15px] font-semibold text-txt-primary", {texts.get(ear.title())} }
                        div { class: "text-[13px] text-txt-tertiary truncate", {current} }
                    }
                    Icon { shape: CHEVRON, size: 20, class: "text-txt-tertiary flex-shrink-0 ml-2" }
                }
                if is_choosing() {
                    div {
                        role: "listbox",
                        class: "bg-surface-base rounded-lg shadow-lg mx-2 mb-2 py-1 border border-border-hard max-h-64 overflow-y-auto",
                        if !is_allowed {
                            div { class: "px-3 py-2 text-[12px] text-txt-tertiary flex gap-1",
                                {texts.get(ear.permission())}
                                button {
                                    r#type: "button",
                                    class: "underline text-accent-primary",
                                    onclick: move |_| phone.ask_for_microphone(),
                                    {texts.get("spaces:sidebar.userArea.enable")}
                                }
                            }
                        } else {
                            Choice {
                                name: usual,
                                is_on: chosen.is_none(),
                                onclick: move |()| {
                                    ear.choose(&phone, None);
                                    is_choosing.set(false);
                                },
                            }
                        }
                        for Device { id , name } in devices {
                            Choice {
                                key: "{id}",
                                name,
                                is_on: Some(&id) == chosen.as_ref(),
                                onclick: move |()| {
                                    ear.choose(&phone, Some(id.clone()));
                                    is_choosing.set(false);
                                },
                            }
                        }
                    }
                }
                div { class: "mx-4 border-t border-border-soft" }
                div { class: "px-4 py-3",
                    div { class: "text-[15px] font-semibold text-txt-primary mb-2",
                        {texts.get(ear.volume_title())}
                    }
                    div { class: OWN_LINE,
                        Slider {
                            value: f64::from(volume),
                            max: f64::from(MOST_VOLUME),
                            name: texts.get(ear.volume_title()),
                            onchange: move |volume| ear.turn(&phone, percent(volume)),
                        }
                    }
                    if ear == Ear::Input {
                        Loudness {}
                    }
                }
                div { class: "mx-4 border-t border-border-soft" }
                button {
                    r#type: "button",
                    class: "w-full px-4 py-3 flex items-center justify-between hover:bg-interactive-hover transition-colors",
                    onclick: move |_| {
                        onclose.call(());
                        windows.open(Window::Settings(SettingsTab::Voice));
                    },
                    span { class: "text-[15px] font-semibold text-txt-primary",
                        {texts.get("spaces:sidebar.userArea.voiceSettings")}
                    }
                    Icon { shape: shapes::GEAR, size: 20, class: "text-txt-tertiary" }
                }
            }
        }
    }
}

#[component]
fn Choice(name: String, is_on: bool, onclick: Callback<()>) -> Element {
    rsx! {
        button {
            r#type: "button",
            role: "option",
            "aria-selected": "{is_on}",
            class: "w-full text-left px-3 py-2 text-sm flex items-center justify-between gap-2 hover:bg-interactive-hover transition-colors",
            class: if is_on { "text-txt-primary" } else { "text-txt-secondary" },
            onclick: move |_| onclick.call(()),
            span { class: "truncate", {name} }
            if is_on {
                Icon { shape: TICK, size: 16, class: "text-accent-primary flex-shrink-0" }
            }
        }
    }
}

/// How loud the microphone is at the moment. Nothing without a call: it is closed then.
#[component]
fn Loudness() -> Element {
    let phone = use_phone();
    use_hook(|| phone.measure(true));
    use_drop(move || phone.measure(false));
    // Drawn again only when another bar lights up, not with every measurement.
    let lit = use_memo(move || {
        let level = phone.level();
        let level = *level.read();
        level.map_or(0, |level| lit_bars(level.decibels))
    });
    rsx! {
        div { class: "flex items-center gap-[3px] mt-2.5",
            for bar in 0..BARS {
                div {
                    key: "{bar}",
                    class: "flex-1 h-[6px] rounded-[1px] transition-colors duration-75",
                    class: if bar < lit() { "bg-txt-tertiary" } else { "bg-interactive-muted" },
                }
            }
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "it is between nothing and all of them"
)]
fn lit_bars(decibels: f32) -> u8 {
    let part = ((decibels - QUIET) / (LOUD - QUIET)).clamp(0.0, 1.0);
    (part * f32::from(BARS)).round() as u8
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::silence(f32::NEG_INFINITY, 0)]
    #[case::the_least(QUIET, 0)]
    #[case::half(-35.0, 10)]
    #[case::the_most(LOUD, BARS)]
    #[case::too_loud(3.0, BARS)]
    fn bars_light_up_with_the_voice(#[case] decibels: f32, #[case] expected: u8) {
        assert_eq!(lit_bars(decibels), expected);
    }
}
