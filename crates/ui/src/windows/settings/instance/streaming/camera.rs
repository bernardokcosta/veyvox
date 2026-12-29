use dioxus::prelude::*;
use veyvox_protocol::admin::{CameraLimits, CameraMode, FRAMERATES, RESOLUTIONS};

use super::{
    Pill,
    draft::{CAMERA_GAP, Camera, Draft, LEAST_KBPS, MOST_KBPS},
    framerate_name, lines_name,
};
use crate::{
    parts::{Select, Toggle},
    texts::use_texts,
    windows::settings::instance::parts::{BOX, Label, NumberLine},
};

/// What to do to the limits.
type Change = Box<dyn Fn(&mut CameraLimits)>;

/// What cameras look like, and whether people choose it themselves.
#[component]
pub(super) fn Cameras(now: Draft, onchange: Callback<Draft>) -> Element {
    let texts = use_texts();
    let known = use_memo(use_reactive!(|now| now));
    let change = use_callback(move |change: Change| {
        let mut next = known.peek().clone();
        change(&mut next.limits.camera);
        onchange.call(next);
    });
    let camera = known().limits.camera;
    let is_fixed = camera.mode == CameraMode::Fixed;
    let modes = [
        (CameraMode::Fixed, "admin:streaming.camera.mode.fixed"),
        (
            CameraMode::UserChoice,
            "admin:streaming.camera.mode.userChoice",
        ),
    ];
    let hint = if is_fixed {
        "admin:streaming.camera.mode.fixedHint"
    } else {
        "admin:streaming.camera.mode.userChoiceHint"
    };
    let resolutions: Vec<_> = camera
        .allowed_resolutions
        .iter()
        .map(|lines| (*lines, lines_name(*lines)))
        .collect();
    let framerates: Vec<_> = camera
        .allowed_framerates
        .iter()
        .map(|framerate| (*framerate, framerate_name(texts, *framerate)))
        .collect();
    let own = |name: &str| {
        let text = texts.get(&format!("admin:streaming.camera.defaults.{name}"));
        rsx! {
            span { class: "block text-[11px] text-txt-tertiary mb-1", {text} }
        }
    };
    rsx! {
        div {
            Label { text: texts.get("admin:streaming.camera.label") }
            p { class: "text-xs text-txt-tertiary mb-2", {texts.get("admin:streaming.camera.description")} }
            div { class: "{BOX} space-y-4",
                div {
                    div { class: "text-xs text-txt-secondary mb-1.5", {texts.get("admin:streaming.camera.mode.label")} }
                    div { class: "flex flex-wrap gap-1.5",
                        for (mode , name) in modes {
                            Pill {
                                key: "{name}",
                                text: texts.get(name),
                                is_on: camera.mode == mode,
                                onclick: move |()| change.call(Box::new(move |camera| camera.mode = mode)),
                            }
                        }
                    }
                    div { class: "text-[11px] text-txt-tertiary mt-1", {texts.get(hint)} }
                }
                div { class: "grid grid-cols-3 gap-2",
                    div {
                        {own("resolution")}
                        Select {
                            value: camera.default_resolution,
                            choices: resolutions,
                            name: texts.get("admin:streaming.camera.defaults.resolution"),
                            onchange: move |lines| {
                                change.call(Box::new(move |camera| camera.default_resolution = lines));
                            },
                        }
                    }
                    div {
                        {own("framerate")}
                        Select {
                            value: camera.default_framerate,
                            choices: framerates,
                            name: texts.get("admin:streaming.camera.defaults.framerate"),
                            onchange: move |framerate| {
                                change.call(Box::new(move |camera| camera.default_framerate = framerate));
                            },
                        }
                    }
                    div {
                        {own("bitrate")}
                        NumberLine {
                            value: camera.default_bitrate_kbps,
                            least: camera.min_bitrate_kbps,
                            most: camera.max_bitrate_kbps,
                            name: texts.get("admin:streaming.camera.defaults.bitrate"),
                            class: "input-standard w-full",
                            onchange: move |kbps| change.call(Box::new(move |camera| camera.set_default(kbps))),
                        }
                    }
                }
                if !is_fixed {
                    Choices { camera, onchange: change }
                }
            }
        }
    }
}

/// What people can choose from.
#[component]
fn Choices(camera: CameraLimits, onchange: Callback<Change>) -> Element {
    const FIELD: &str = "input-standard w-24 px-2 py-0.5 text-xs";
    let texts = use_texts();
    let custom = texts.get("admin:streaming.camera.quality.allowCustom");
    let least = texts.get("admin:streaming.camera.quality.min");
    let most = texts.get("admin:streaming.camera.quality.max");
    rsx! {
        div {
            div { class: "text-xs text-txt-secondary mb-1.5", {texts.get("admin:streaming.camera.quality.resolutions")} }
            div { class: "flex flex-wrap gap-1.5",
                for lines in RESOLUTIONS.iter().copied() {
                    Pill {
                        key: "{lines}",
                        text: lines_name(lines),
                        is_on: camera.allowed_resolutions.contains(&lines),
                        onclick: move |()| onchange.call(Box::new(move |camera| camera.toggle_resolution(lines))),
                    }
                }
            }
        }
        div {
            div { class: "text-xs text-txt-secondary mb-1.5", {texts.get("admin:streaming.camera.quality.framerates")} }
            div { class: "flex flex-wrap gap-1.5",
                for framerate in FRAMERATES.iter().copied() {
                    Pill {
                        key: "{framerate}",
                        text: framerate_name(texts, framerate),
                        is_on: camera.allowed_framerates.contains(&framerate),
                        onclick: move |()| onchange.call(Box::new(move |camera| camera.toggle_framerate(framerate))),
                    }
                }
            }
        }
        div {
            div { class: "text-xs text-txt-secondary mb-1.5", {texts.get("admin:streaming.camera.quality.bitrateRange")} }
            div { class: "flex items-center gap-2",
                span { class: "text-[11px] text-txt-tertiary", {least.clone()} }
                NumberLine {
                    value: camera.min_bitrate_kbps,
                    least: LEAST_KBPS,
                    most: camera.max_bitrate_kbps - CAMERA_GAP,
                    name: least,
                    class: FIELD,
                    onchange: move |kbps| onchange.call(Box::new(move |camera| camera.set_least(kbps))),
                }
                span { class: "text-[11px] text-txt-tertiary", {most.clone()} }
                NumberLine {
                    value: camera.max_bitrate_kbps,
                    least: camera.min_bitrate_kbps + CAMERA_GAP,
                    most: MOST_KBPS,
                    name: most,
                    class: FIELD,
                    onchange: move |kbps| onchange.call(Box::new(move |camera| camera.set_most(kbps))),
                }
                span { class: "text-[11px] text-txt-tertiary", {texts.get("admin:streaming.units.kbpsLabel")} }
            }
        }
        div { class: "flex items-center justify-between",
            div {
                div { class: "text-sm text-txt-primary", {custom.clone()} }
                div { class: "text-xs text-txt-tertiary", {texts.get("admin:streaming.camera.quality.allowCustomHint")} }
            }
            Toggle {
                is_on: camera.allow_custom_bitrate,
                name: custom,
                onchange: move |is_on| onchange.call(Box::new(move |camera| camera.allow_custom_bitrate = is_on)),
            }
        }
        if camera.is_demanding() {
            div { class: "text-[11px] text-accent-amber/90", {texts.get("admin:streaming.camera.highEndWarning")} }
        }
    }
}
