//! The camera: which one, how good, and what it sees.

use dioxus::prelude::*;
use veyvox_call::{
    engine::{Leave, Problem, Side, View},
    quality::CameraChoice,
};
use veyvox_protocol::{admin::CameraMode, media::Source};

use super::{DeviceList, told_apart};
use crate::{
    calls::{Film, Fit, is_mirrored, use_call, use_phone},
    parts::{Group, Icon, OWN_LINE, Slider},
    texts::use_texts,
};

const LENS: &str =
    "M17 10.5V7a1 1 0 00-1-1H4a1 1 0 00-1 1v10a1 1 0 001 1h12a1 1 0 001-1v-3.5l4 4v-11l-4 4z";
const PLAY: &str = "M8 5v14l11-7z";
/// The own camera.
const PREVIEW: View = View {
    user_id: None,
    source: Source::Camera,
};
const BITRATE_STEP: f64 = 100.0;

const fn problem_text(problem: Problem) -> &'static str {
    match problem {
        Problem::Busy => "inUse",
        Problem::Missing => "notFound",
        Problem::Denied | Problem::Cancelled | Problem::Failed => "generic",
    }
}

/// Where the system lets somebody allow it again.
const fn system_text() -> &'static str {
    if cfg!(target_family = "wasm") {
        "settings:voice.video.blocked.browser"
    } else if cfg!(windows) {
        "settings:voice.video.blocked.windows"
    } else if cfg!(target_os = "macos") {
        "settings:voice.video.blocked.mac"
    } else {
        "settings:voice.video.blocked.other"
    }
}

#[component]
pub(super) fn Camera() -> Element {
    let texts = use_texts();
    let phone = use_phone();
    // Nobody sees it any more, so the light goes off.
    use_drop(move || phone.act(veyvox_call::session::Session::stop_testing_camera));
    let problem = use_call(veyvox_call::session::Session::camera_problem);
    // Once it was refused twice, only the system can allow it.
    let mut is_blocked = use_signal(|| false);
    let test = move || {
        let was_denied = phone.session().peek().camera_problem() == Some(Problem::Denied);
        is_blocked.set(was_denied);
        phone.act(veyvox_call::session::Session::test_camera);
    };
    let get = |key: &str| texts.get(&format!("settings:voice.video.{key}"));
    let leave = phone.devices().read().camera_leave;
    if problem == Some(Problem::Denied) || leave == Leave::Refused {
        return rsx! {
            div {
                Group { title: get("title"),
                    div { class: "space-y-2",
                        div { class: "text-sm text-txt-primary", "⚠ " {get("accessDenied.title")} }
                        div { class: "text-xs text-txt-tertiary",
                            {if is_blocked() { texts.get(system_text()) } else { get("accessDenied.description") }}
                        }
                        button {
                            r#type: "button",
                            class: "text-xs px-3 py-1.5 rounded-md bg-surface-base hover:bg-interactive-hover text-txt-secondary transition-colors touch:min-h-10",
                            onclick: {
                                let mut test = test;
                                move |_| test()
                            },
                            {get("accessDenied.retry")}
                        }
                    }
                }
                Quality {}
            }
        };
    }
    if leave == Leave::Unasked {
        return rsx! {
            div {
                Group { title: get("title"),
                    div { class: "space-y-3",
                        div { class: "aspect-video w-full rounded-lg bg-surface-base overflow-hidden relative flex flex-col items-center justify-center text-center px-6",
                            Icon { shape: LENS, size: 32, class: "text-txt-tertiary mb-2" }
                            div { class: "text-sm text-txt-secondary mb-1", {get("permissionPrompt.description")} }
                        }
                        button {
                            r#type: "button",
                            class: "w-full text-[13px] px-3 py-2 rounded-md bg-accent-primary hover:bg-accent-primary-hover active:bg-accent-primary-active text-white font-medium transition-colors touch:min-h-10",
                            onclick: {
                                let mut test = test;
                                move |_| test()
                            },
                            {get("permissionPrompt.enable")}
                        }
                    }
                }
                Quality {}
            }
        };
    }
    rsx! {
        Group { title: get("title"),
            Preview {
                problem,
                ontest: {
                    let mut test = test;
                    move |()| test()
                },
            }
            Which {}
            Quality {}
        }
    }
}

/// What the camera sees, once somebody asked for it: its light is on then.
#[component]
fn Preview(#[props(!optional)] problem: Option<Problem>, ontest: Callback<()>) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let (is_tested, is_on, camera) = use_call(|session| {
        (
            session.is_testing_camera(),
            session.is_camera_on(),
            session.settings().camera.clone(),
        )
    });
    let get = |key: &str| texts.get(&format!("settings:voice.video.{key}"));
    rsx! {
        div { class: "aspect-video w-full rounded-lg bg-surface-base overflow-hidden relative mb-3 group",
            if is_tested || is_on {
                div { class: "absolute inset-0",
                    Film { view: PREVIEW, fit: Fit::Filled, is_mirrored: is_mirrored(camera.as_deref()) }
                }
            } else {
                button {
                    r#type: "button",
                    "aria-label": get("preview.testAria"),
                    class: "absolute inset-0 flex flex-col items-center justify-center text-txt-tertiary hover:text-txt-secondary hover:bg-tint/[0.02] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-accent-primary",
                    onclick: move |_| ontest.call(()),
                    Icon { shape: PLAY, size: 40, class: "mb-2" }
                    span { class: "text-xs", {get("preview.testHint")} }
                }
            }
            if is_tested {
                button {
                    r#type: "button",
                    class: "absolute top-2 right-2 rounded-md bg-black/60 hover:bg-black/75 text-white/90 transition-colors focus-visible:opacity-100 flex items-center justify-center text-[11px] px-2 py-1 opacity-0 group-hover:opacity-100",
                    onclick: move |_| phone.act(veyvox_call::session::Session::stop_testing_camera),
                    {get("preview.stop")}
                }
            }
            if let Some(problem) = problem {
                div { class: "absolute inset-0 flex flex-col items-center justify-center bg-surface-base/90 text-xs text-txt-tertiary text-center px-4 gap-2",
                    div { {get(&format!("previewError.{}", problem_text(problem)))} }
                    button {
                        r#type: "button",
                        class: "text-[11px] px-2 py-1 rounded-md bg-surface-base hover:bg-interactive-hover text-txt-secondary transition-colors touch:min-h-10",
                        onclick: move |_| ontest.call(()),
                        {get("preview.retry")}
                    }
                }
            }
        }
    }
}

/// Which camera it is.
#[component]
fn Which() -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let (chosen, is_open) = use_call(|session| {
        (
            session.settings().camera.clone(),
            session.is_testing_camera() || session.is_camera_on(),
        )
    });
    let get = |key: &str| texts.get(&format!("settings:voice.video.camera.{key}"));
    let sides: Vec<Side> = {
        let devices = phone.devices();
        let devices = devices.read();
        let cameras = devices.cameras.iter();
        cameras.filter_map(|camera| Side::of(&camera.id)).collect()
    };
    if !sides.is_empty() {
        let shown = chosen.as_deref().and_then(Side::of).unwrap_or(Side::Front);
        return rsx! {
            div { class: "text-[13px] font-medium text-txt-primary mb-1.5", {get("label")} }
            div { class: "grid grid-cols-2 gap-1.5",
                for side in sides {
                    button {
                        key: "{side.id()}",
                        r#type: "button",
                        "aria-pressed": "{side == shown}",
                        class: "min-h-[44px] px-3 rounded-lg text-[13px] font-medium transition-colors",
                        class: if side == shown { "bg-accent-primary text-white" } else { "bg-surface-base text-txt-secondary" },
                        onclick: move |_| phone.set(|it| it.camera = Some(side.id().to_owned())),
                        {
                            texts
                                .get(
                                    match side {
                                        Side::Front => "voice:camera.front",
                                        Side::Back => "voice:camera.rear",
                                    },
                                )
                        }
                    }
                }
            }
        };
    }
    let cameras = told_apart(phone.devices().read().cameras.clone(), |number| {
        texts.fill(
            "settings:voice.video.camera.fallbackName",
            &[("number", &number)],
        )
    });
    // Without a choice it is the first one.
    let used = cameras
        .first()
        .filter(|_| chosen.is_none() && is_open)
        .map(|camera| camera.name.clone());
    let has_none = cameras.is_empty();
    rsx! {
        div { class: "text-[13px] font-medium text-txt-primary mb-1.5", {get("label")} }
        DeviceList {
            devices: cameras,
            chosen,
            usual: get("auto"),
            onchange: move |id| phone.set(|it| it.camera = id),
        }
        if let Some(label) = used {
            div { class: "text-xs text-txt-tertiary mt-1",
                {texts.fill("settings:voice.video.camera.currentlyUsing", &[("label", &label)])}
            }
        }
        if has_none {
            div { class: "text-xs text-txt-tertiary mt-1", {get("none")} }
        }
    }
}

fn lines(height: i64) -> String {
    if height == 2160 {
        "4K".to_owned()
    } else {
        format!("{height}p")
    }
}

/// How good its pictures are, as far as this server lets somebody choose that.
#[component]
fn Quality() -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let (choice, limits) = use_call(|session| {
        (
            session.settings().camera_quality,
            session.limits().camera.clone(),
        )
    });
    let fitted = choice.fitted(&limits);
    let kbps = fitted
        .custom_bitrate_kbps
        .unwrap_or(limits.default_bitrate_kbps);
    let bitrate = texts.fill("common:units.kbps", &[("value", &kbps)]);
    let change = move |change: &dyn Fn(&mut CameraChoice)| {
        phone.set(|settings| change(&mut settings.camera_quality));
    };
    let get = |key: &str| texts.get(&format!("settings:voice.video.camera.quality.{key}"));
    rsx! {
        div { class: "mt-4 pt-3 border-t border-tint/[0.06]",
            div { class: "text-[13px] font-medium text-txt-primary mb-1.5", {get("label")} }
            if limits.mode == CameraMode::Fixed {
                div { class: "text-xs text-txt-tertiary",
                    {
                        texts
                            .fill(
                                "settings:voice.video.camera.quality.managed",
                                &[
                                    ("resolution", &lines(fitted.height)),
                                    ("fps", &fitted.fps),
                                    ("bitrate", &bitrate),
                                ],
                            )
                    }
                }
            } else {
                div { class: "space-y-3",
                    div {
                        div { class: "text-xs text-txt-secondary mb-1.5", {get("resolution")} }
                        div { class: "flex flex-wrap gap-1.5",
                            for height in limits.allowed_resolutions.clone() {
                                Pill {
                                    key: "{height}",
                                    label: lines(height),
                                    is_on: fitted.height == height,
                                    onclick: move |()| change(&|it| it.height = height),
                                }
                            }
                        }
                    }
                    div {
                        div { class: "text-xs text-txt-secondary mb-1.5", {get("framerate")} }
                        div { class: "flex flex-wrap gap-1.5",
                            for fps in limits.allowed_framerates.clone() {
                                Pill {
                                    key: "{fps}",
                                    label: texts.fill("settings:voice.video.camera.quality.fps", &[("value", &fps)]),
                                    is_on: fitted.fps == fps,
                                    onclick: move |()| change(&|it| it.fps = fps),
                                }
                            }
                        }
                    }
                    if limits.allow_custom_bitrate {
                        div {
                            div { class: "flex items-center justify-between mb-1.5",
                                span { class: "text-xs text-txt-secondary", {get("bitrate")} }
                                span { class: "text-xs text-txt-tertiary", {bitrate} }
                            }
                            Bitrate {
                                kbps,
                                least: limits.min_bitrate_kbps,
                                most: limits.max_bitrate_kbps,
                                name: get("bitrate"),
                                onchange: move |kbps| change(&|it| it.custom_bitrate_kbps = Some(kbps)),
                            }
                            if fitted.custom_bitrate_kbps.is_some() {
                                button {
                                    r#type: "button",
                                    class: "mt-1 text-[11px] text-txt-tertiary hover:text-txt-secondary transition-colors",
                                    onclick: move |_| change(&|it| it.custom_bitrate_kbps = None),
                                    {get("useDefault")}
                                }
                            }
                        }
                    } else {
                        div { class: "text-xs text-txt-tertiary", {bitrate} }
                    }
                }
            }
        }
    }
}

#[component]
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "a few thousand at most"
)]
fn Bitrate(kbps: i64, least: i64, most: i64, name: String, onchange: Callback<i64>) -> Element {
    rsx! {
        div { class: OWN_LINE,
            Slider {
                value: kbps as f64,
                min: least as f64,
                max: most as f64,
                step: BITRATE_STEP,
                name,
                onchange: move |kbps: f64| onchange.call(kbps.round() as i64),
            }
        }
    }
}

#[component]
fn Pill(label: String, is_on: bool, onclick: Callback<()>) -> Element {
    rsx! {
        button {
            r#type: "button",
            "aria-pressed": "{is_on}",
            class: "px-2.5 py-1 rounded text-xs font-medium transition-colors touch:min-h-10",
            class: if is_on { "bg-accent-primary text-white" } else { "bg-surface-base text-txt-secondary hover:bg-interactive-hover" },
            onclick: move |_| onclick.call(()),
            {label}
        }
    }
}
