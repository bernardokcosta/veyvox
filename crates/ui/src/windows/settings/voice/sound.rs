//! The microphone and the speakers.

use dioxus::prelude::*;
use veyvox_call::{
    engine::{Clip, Leave, SpeakersBy},
    settings::GATE_RANGE,
};

use super::{DeviceList, Line, Volume, told_apart};
use crate::{
    calls::{effect_volume, use_call, use_phone},
    parts::{BARE_THUMB, Group, Icon, Slider},
    texts::{Texts, use_texts},
};

const SPEAKER: &str =
    "M3 9v6h4l5 5V4L7 9H3zm13.5 3c0-1.77-1.02-3.29-2.5-4.03v8.05c1.48-.73 2.5-2.25 2.5-4.02z";

/// Devices without a name are rare enough that they are only counted.
fn unnamed(texts: Texts, kind: &str) -> impl Fn(usize) -> String {
    let name = texts.get(&format!("settings:voice.{kind}.title"));
    move |number| format!("{name} {number}")
}

#[component]
pub(super) fn Input() -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let (chosen, volume, is_gated, threshold, has_call) = use_call(|session| {
        let it = session.settings();
        (
            it.microphone.clone(),
            it.input_volume,
            it.gate,
            it.gate_threshold_db,
            session.room().is_some(),
        )
    });
    let devices = phone.devices().read().clone();
    let microphones = told_apart(devices.microphones, unnamed(texts, "input"));
    let get = |key: &str| texts.get(&format!("settings:voice.input.{key}"));
    // Which one the system chose is only said of one that is open.
    let used = microphones
        .iter()
        .find(|it| {
            has_call && chosen.is_none() && Some(&it.id) == devices.default_microphone.as_ref()
        })
        .map(|it| it.name.clone());
    let has_none = microphones.is_empty();
    let decibels = format!("{threshold:.0}");
    let threshold_text = texts.fill("common:units.db", &[("value", &decibels)]);
    match devices.microphone_leave {
        Leave::Given => {}
        Leave::Refused => {
            return rsx! {
                Group { title: get("title"),
                    div { class: "space-y-2",
                        div { class: "text-sm text-txt-primary", "⚠ " {get("accessDenied.title")} }
                        div { class: "text-xs text-txt-tertiary", {get("accessDenied.description")} }
                        button {
                            r#type: "button",
                            class: "text-xs px-3 py-1.5 rounded-md bg-surface-base hover:bg-interactive-hover text-txt-secondary transition-colors touch:min-h-10",
                            onclick: move |_| phone.ask_for_microphone(),
                            {get("accessDenied.retry")}
                        }
                    }
                }
            };
        }
        Leave::Unasked => {
            return rsx! {
                Group { title: get("title"),
                    Allow {
                        why: get("permissionPrompt.description"),
                        name: get("permissionPrompt.enable"),
                    }
                }
            };
        }
    }
    rsx! {
        Group { title: get("title"),
            div { class: "space-y-3",
                DeviceList {
                    devices: microphones,
                    chosen,
                    usual: get("device.systemDefault"),
                    onchange: move |id| phone.set(|it| it.microphone = id),
                }
                if let Some(label) = used {
                    div { class: "text-xs text-txt-tertiary -mt-1",
                        {texts.fill("settings:voice.input.device.currentlyUsing", &[("label", &label)])}
                    }
                }
                if has_none {
                    div { class: "text-xs text-txt-tertiary", {get("device.none")} }
                }
                div {
                    Volume {
                        name: get("volume.label"),
                        title_class: "text-[13px] font-medium text-txt-primary",
                        gap: "mb-1.5",
                        volume,
                        onchange: move |volume| phone.set(|it| it.input_volume = volume),
                    }
                }
                div {
                    Line {
                        label: get("gate.label"),
                        hint: get("gate.description"),
                        class: "py-1",
                        label_class: "text-[13px] font-medium",
                        is_on: is_gated,
                        onchange: move |is_on| phone.set(|it| it.gate = is_on),
                    }
                    div { class: "mt-2",
                        Meter { is_gated, threshold }
                    }
                    div { class: "flex items-start justify-between gap-3 mt-1.5",
                        div { class: "text-xs text-txt-tertiary", {get("meter.hint")} }
                        if is_gated {
                            div { class: "text-xs text-txt-tertiary tabular-nums flex-shrink-0", {threshold_text} }
                        }
                    }
                }
            }
        }
    }
}

/// Lets the browser ask for the microphone. Without that it names no speakers either.
#[component]
fn Allow(why: String, name: String) -> Element {
    let phone = use_phone();
    rsx! {
        div { class: "space-y-2",
            div { class: "text-xs text-txt-tertiary", {why} }
            button {
                r#type: "button",
                class: "text-[13px] px-3 py-2 rounded-md bg-accent-primary hover:bg-accent-primary-hover text-white font-medium transition-colors touch:min-h-10",
                onclick: move |_| phone.ask_for_microphone(),
                {name}
            }
        }
    }
}

/// How far along the line a level is.
fn part_of(decibels: f32) -> f32 {
    let (floor, ceiling) = GATE_RANGE;
    ((decibels - floor) / (ceiling - floor)).clamp(0.0, 1.0)
}

/// How loud the microphone is, and from where on it is let through. What it shows is what
/// decides that. Empty without a call: the microphone is closed then.
#[component]
fn Meter(is_gated: bool, threshold: f32) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    use_hook(|| phone.measure(true));
    use_drop(move || phone.measure(false));
    let level = *phone.level().read();
    let width = level.map_or(0.0, |level| part_of(level.decibels)) * 100.0;
    let color = match (level.is_some_and(|level| level.is_voice), is_gated) {
        (true, _) => "bg-status-online",
        (false, true) => "bg-accent-amber",
        (false, false) => "bg-txt-tertiary",
    };
    let part = f64::from(part_of(threshold));
    // Where the middle of the handle is.
    let middle = format!(
        "calc({}% + {}px)",
        part * 100.0,
        BARE_THUMB / 2.0 - part * BARE_THUMB
    );
    rsx! {
        div { class: "relative h-5 flex items-center",
            div { class: "absolute inset-x-0 h-2 rounded-full overflow-hidden bg-interactive-muted",
                if is_gated {
                    div {
                        class: "absolute inset-y-0 left-0 bg-accent-amber/20",
                        style: "width:{middle}",
                    }
                    div {
                        class: "absolute inset-y-0 right-0 bg-status-online/20",
                        style: "left:{middle}",
                    }
                }
                div {
                    class: "absolute inset-y-0 left-0 rounded-full transition-[width] duration-75 {color}",
                    style: "width:{width}%",
                }
            }
            if is_gated {
                Slider {
                    is_bare: true,
                    value: f64::from(threshold),
                    min: f64::from(GATE_RANGE.0),
                    max: f64::from(GATE_RANGE.1),
                    name: texts.get("settings:voice.input.gate.thresholdLabel"),
                    onchange: move |decibels: f64| {
                        #[expect(clippy::cast_possible_truncation, reason = "a whole number up to 100")]
                        let decibels = decibels as f32;
                        phone.set(|it| it.gate_threshold_db = decibels);
                    },
                }
            }
        }
    }
}

#[component]
pub(super) fn Output() -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let (chosen, volume) = use_call(|session| {
        let it = session.settings();
        (it.speakers.clone(), it.output_volume)
    });
    let devices = phone.devices().read().clone();
    if devices.speakers_by == SpeakersBy::SystemAlone {
        return rsx! {};
    }
    let get = |key: &str| texts.get(&format!("settings:voice.output.{key}"));
    rsx! {
        Group { title: get("title"),
            div { class: "space-y-3",
                if devices.microphone_leave != Leave::Given {
                    Allow {
                        why: get("permissionPrompt.description"),
                        name: get("permissionPrompt.enable"),
                    }
                } else if devices.speakers_by == SpeakersBy::System {
                    div { class: "text-xs text-txt-tertiary", {get("device.unsupported")} }
                } else {
                    DeviceList {
                        devices: told_apart(devices.speakers, unnamed(texts, "output")),
                        chosen,
                        usual: get("device.systemDefault"),
                        onchange: move |id| phone.set(|it| it.speakers = id),
                    }
                }
                div {
                    Volume {
                        name: get("volume.label"),
                        title_class: "text-[13px] font-medium text-txt-primary",
                        gap: "mb-1.5",
                        volume,
                        onchange: move |volume| phone.set(|it| it.output_volume = volume),
                    }
                }
                button {
                    r#type: "button",
                    class: "w-full text-[13px] px-3 py-2 rounded-md bg-surface-base hover:bg-interactive-hover text-txt-primary transition-colors flex items-center justify-center gap-2 touch:min-h-10",
                    onclick: move |_| {
                        let volume = effect_volume(phone.choices().peek().effects_volume);
                        phone.play(Clip::Tone, volume);
                    },
                    Icon { shape: SPEAKER, size: 14 }
                    {get("testSound")}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::nothing(f32::NEG_INFINITY, 0.0)]
    #[case::the_floor(-100.0, 0.0)]
    #[case::the_usual_threshold(-50.0, 0.5)]
    #[case::the_ceiling(0.0, 1.0)]
    #[case::too_loud(6.0, 1.0)]
    fn a_level_has_its_place_on_the_line(#[case] decibels: f32, #[case] expected: f32) {
        assert!((part_of(decibels) - expected).abs() < f32::EPSILON);
    }
}
