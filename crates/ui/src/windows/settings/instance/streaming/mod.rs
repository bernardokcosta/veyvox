//! How people may share their screen and show themselves.

mod bitrates;
mod camera;
mod draft;
mod matrix;

use dioxus::prelude::*;
use veyvox_client::api::Failure;
use veyvox_protocol::admin::{FRAMERATES, RESOLUTIONS, Resolution, StreamingLimits};

use self::{
    camera::Cameras,
    draft::{Draft, LEAST_KBPS, MOST_KBPS, number},
    matrix::Matrix,
};
use super::parts::{BOX, Heading, Label, NumberLine, Wrong};
use crate::{
    account::use_api,
    parts::{SaveBar, Slider, Toggle, Tone, use_toasts},
    texts::{Texts, use_texts},
};

/// Where the sliders end. More can be typed.
const SLIDER_MOST: i64 = 100_000;
/// The least the lowest and the highest bitrate are apart.
const GAP: i64 = 500;
const STEPS: [i64; 6] = [100, 250, 500, 1000, 2500, 5000];
const LEAST_STEP: i64 = 50;
const MOST_STEP: i64 = 5000;
const WARNING: &str = "M8.485 2.495c.673-1.167 2.357-1.167 3.03 0l6.28 10.875c.673 1.167-.168 2.625-1.516 2.625H3.72c-1.347 0-2.189-1.458-1.515-2.625L8.485 2.495zM10 6a.75.75 0 01.75.75v3.5a.75.75 0 01-1.5 0v-3.5A.75.75 0 0110 6zm0 9a1 1 0 100-2 1 1 0 000 2z";

/// `1080p`
fn lines_name(lines: i64) -> String {
    if lines == 2160 {
        "4K".to_owned()
    } else {
        format!("{lines}p")
    }
}

fn resolution_name(resolution: Resolution) -> String {
    match resolution {
        Resolution::Lines(lines) => lines_name(lines),
        // The clients have never translated it.
        Resolution::Native => "Native".to_owned(),
    }
}

fn framerate_name(texts: Texts, framerate: i64) -> String {
    texts.fill("admin:streaming.units.fps", &[("value", &framerate)])
}

/// `8 Mbps`, `500 kbps`
fn bitrate_name(texts: Texts, kbps: i64) -> String {
    let (key, value) = if kbps >= 1000 {
        ("common:units.mbps", texts.tenths(number(kbps) / 1000.0))
    } else {
        let kbps = u64::try_from(kbps).unwrap_or_default();
        ("common:units.kbps", texts.number(kbps))
    };
    texts.fill(key, &[("value", &value)])
}

/// One of several things that can be on.
#[component]
fn Pill(text: String, is_on: bool, onclick: Callback<()>) -> Element {
    rsx! {
        button {
            r#type: "button",
            "aria-pressed": "{is_on}",
            class: "px-3 py-1.5 rounded text-[13px] font-medium transition-colors cursor-pointer select-none touch:min-h-10",
            class: if is_on { "bg-accent-primary text-white" } else { "bg-surface-elevated text-txt-secondary hover:bg-interactive-hover" },
            onclick: move |_| onclick.call(()),
            {text}
        }
    }
}

/// Something that can go wrong with these settings.
#[component]
fn Caution(title: String, hint: String) -> Element {
    rsx! {
        div { class: "p-3 bg-accent-amber/10 border border-accent-amber/30 rounded-lg",
            div { class: "flex items-start gap-2",
                svg {
                    class: "w-4 h-4 text-accent-amber mt-0.5 shrink-0",
                    width: "16",
                    height: "16",
                    view_box: "0 0 20 20",
                    fill: "currentColor",
                    path { fill_rule: "evenodd", clip_rule: "evenodd", d: WARNING }
                }
                div { class: "text-xs text-accent-amber/90 leading-relaxed",
                    span { class: "font-semibold", {title} }
                    " {hint}"
                }
            }
        }
    }
}

#[component]
pub(super) fn Streaming() -> Element {
    let texts = use_texts();
    let toasts = use_toasts();
    let account = use_api();
    // What the server has, and what somebody made of it.
    let mut saved = use_signal(|| None::<Draft>);
    let mut draft = use_signal(|| None::<Draft>);
    let mut has_failed = use_signal(|| false);
    let mut is_loading = use_signal(|| false);
    let mut is_saving = use_signal(|| false);
    let mut failure = use_signal(|| None::<Failure>);
    let mut keep = move |limits: StreamingLimits| {
        let known = Draft::of(limits);
        saved.set(Some(known.clone()));
        draft.set(Some(known));
    };
    let load = move || async move {
        let Some(api) = account.peek().clone() else {
            return;
        };
        // The failure stays until there is an answer, with the button that asks again.
        is_loading.set(true);
        let answer = api.streaming_limits().await;
        is_loading.set(false);
        has_failed.set(answer.is_err());
        if let Ok(limits) = answer {
            keep(limits);
        }
    };
    use_future(load);
    let change = use_callback(move |next: Draft| draft.set(Some(next)));

    let Some(now) = draft() else {
        return if has_failed() {
            rsx! {
                div { class: "p-2 bg-accent-rose/10 border border-accent-rose/30 rounded text-txt-danger text-sm flex flex-wrap items-center gap-3",
                    span { {texts.get("common:states.loadSettingsFailed")} }
                    button {
                        r#type: "button",
                        class: "font-medium underline underline-offset-2 hover:no-underline transition-all disabled:no-underline disabled:opacity-60 disabled:cursor-default",
                        disabled: is_loading(),
                        onclick: move |_| {
                            spawn(load());
                        },
                        {texts.get("common:actions.retry")}
                    }
                }
            }
        } else {
            rsx! {
                div { class: "text-sm text-txt-tertiary", {texts.get("common:states.loadingSettings")} }
            }
        };
    };
    let save = move |()| {
        let (Some(api), Some(now)) = (account.peek().clone(), draft.peek().clone()) else {
            return;
        };
        is_saving.set(true);
        failure.set(None);
        spawn(async move {
            match api.change_streaming(&now.change()).await {
                Ok(limits) => {
                    keep(limits);
                    toasts.show(Tone::Success, texts.get("common:states.settingsSaved"));
                }
                Err(why) => failure.set(Some(why)),
            }
            is_saving.set(false);
        });
    };
    let most = now.limits.max_bitrate_kbps;
    rsx! {
        div { class: "space-y-5",
            Heading {
                title: texts.get("admin:streaming.title"),
                hint: texts.get("admin:streaming.description"),
            }
            Bandwidth { now: now.clone(), onchange: change }
            Quality { now: now.clone(), onchange: change }
            if now.is_demanding() {
                Caution {
                    title: texts.get("admin:streaming.highEndWarning.title"),
                    hint: texts.get("admin:streaming.highEndWarning.description"),
                }
            }
            Matrix { now: now.clone(), onchange: change }
            Cameras { now: now.clone(), onchange: change }
            if now.bitrates.exceeds(most) {
                Caution {
                    title: texts.get("admin:streaming.capWarning.title"),
                    hint: texts.fill(
                        "admin:streaming.capWarning.description",
                        &[("max", &bitrate_name(texts, most))],
                    ),
                }
            }
            if let Some(failure) = failure() {
                Wrong { text: texts.failure(&failure) }
            }
            if *draft.read() != *saved.read() {
                SaveBar {
                    is_busy: is_saving(),
                    onsave: save,
                    onreset: move |()| {
                        let known = saved.peek().clone();
                        draft.set(known);
                        failure.set(None);
                    },
                }
            }
        }
    }
}

/// How many bits a screen may take.
#[component]
fn Bandwidth(now: Draft, onchange: Callback<Draft>) -> Element {
    let texts = use_texts();
    let known = use_memo(use_reactive!(|now| now));
    let limits = known().limits;
    let change = move |change: &dyn Fn(&mut StreamingLimits)| {
        let mut next = known.peek().clone();
        change(&mut next.limits);
        onchange.call(next);
    };
    let (least, most) = (limits.min_bitrate_kbps, limits.max_bitrate_kbps);
    let custom = texts.get("admin:streaming.bandwidth.customBitrate.label");
    rsx! {
        div {
            Label { text: texts.get("admin:streaming.bandwidth.label") }
            p { class: "text-xs text-txt-tertiary mb-2", {texts.get("admin:streaming.bandwidth.description")} }
            div { class: "{BOX} space-y-4",
                div { class: "flex items-center justify-between",
                    div {
                        div { class: "text-sm text-txt-primary", {custom.clone()} }
                        div { class: "text-xs text-txt-tertiary",
                            {texts.get("admin:streaming.bandwidth.customBitrate.description")}
                        }
                    }
                    Toggle {
                        is_on: limits.allow_custom_bitrate,
                        name: custom,
                        onchange: move |is_on| change(&|limits| limits.allow_custom_bitrate = is_on),
                    }
                }
                div {
                    div { class: "text-xs text-txt-secondary mb-1.5", {texts.get("admin:streaming.bandwidth.range")} }
                    div { class: "flex items-start gap-3",
                        Bound {
                            name: texts.get("admin:streaming.bandwidth.min"),
                            value: least,
                            least: LEAST_KBPS,
                            slider_most: SLIDER_MOST.min(most - GAP),
                            step: 100,
                            onchange: move |kbps| change(&|limits| limits.min_bitrate_kbps = kbps),
                        }
                        Bound {
                            name: texts.get("admin:streaming.bandwidth.max"),
                            value: most,
                            least: least + GAP,
                            slider_most: SLIDER_MOST,
                            step: 500,
                            onchange: move |kbps| change(&|limits| limits.max_bitrate_kbps = kbps),
                        }
                    }
                }
                div { class: "pt-2 border-t border-tint/[0.04]",
                    div { class: "flex items-center gap-2 mb-1.5",
                        span { class: "text-[11px] text-txt-tertiary", {texts.get("admin:streaming.bandwidth.step")} }
                        NumberLine {
                            value: limits.bitrate_step_kbps,
                            least: LEAST_STEP,
                            most: MOST_STEP,
                            name: texts.get("admin:streaming.bandwidth.step"),
                            class: "input-standard w-14 px-1.5 py-0 text-[11px] text-center",
                            onchange: move |step| change(&|limits| limits.bitrate_step_kbps = step),
                        }
                        span { class: "text-[11px] text-txt-tertiary", {texts.get("admin:streaming.units.kbpsLabel")} }
                    }
                    div { class: "flex flex-wrap gap-1",
                        for step in STEPS {
                            button {
                                key: "{step}",
                                r#type: "button",
                                "aria-pressed": "{limits.bitrate_step_kbps == step}",
                                class: "px-2 py-0.5 rounded text-[11px] font-medium transition-colors cursor-pointer select-none touch:min-h-10",
                                class: if limits.bitrate_step_kbps == step { "bg-accent-primary text-white" } else { "bg-surface-elevated text-txt-secondary hover:bg-interactive-hover" },
                                onclick: move |_| change(&|limits| limits.bitrate_step_kbps = step),
                                {bitrate_name(texts, step)}
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The lowest or the highest bitrate: roughly on a line, exactly in a field.
#[component]
fn Bound(
    name: String,
    value: i64,
    least: i64,
    slider_most: i64,
    step: i64,
    onchange: Callback<i64>,
) -> Element {
    let texts = use_texts();
    rsx! {
        div { class: "flex-1 space-y-1.5",
            div { class: "text-[11px] text-txt-tertiary block", {name.clone()} }
            div { class: "pb-0.5",
                Slider {
                    value: number(value.min(SLIDER_MOST)),
                    min: number(least),
                    max: number(slider_most),
                    step: number(step),
                    name: name.clone(),
                    onchange: move |kbps: f64| {
                        #[expect(
                            clippy::cast_possible_truncation,
                            reason = "the line ends long before that matters"
                        )]
                        onchange.call(kbps.round() as i64);
                    },
                }
            }
            div { class: "flex items-center gap-1.5",
                NumberLine {
                    value,
                    least,
                    most: MOST_KBPS,
                    name,
                    class: "input-standard w-20 px-2 py-0.5 text-xs",
                    onchange,
                }
                span { class: "text-[11px] text-txt-tertiary", {bitrate_name(texts, value)} }
            }
        }
    }
}

/// How large and how smooth a screen may be.
#[component]
fn Quality(now: Draft, onchange: Callback<Draft>) -> Element {
    let texts = use_texts();
    let known = use_memo(use_reactive!(|now| now));
    let resolutions = RESOLUTIONS
        .iter()
        .map(|lines| Resolution::Lines(*lines))
        .chain([Resolution::Native]);
    let limits = known().limits;
    rsx! {
        div {
            Label { text: texts.get("admin:streaming.quality.label") }
            p { class: "text-xs text-txt-tertiary mb-2", {texts.get("admin:streaming.quality.description")} }
            div { class: "{BOX} space-y-4",
                div {
                    div { class: "text-xs text-txt-secondary mb-1.5", {texts.get("admin:streaming.quality.resolutions")} }
                    div { class: "flex flex-wrap gap-1.5",
                        for resolution in resolutions {
                            Pill {
                                key: "{resolution:?}",
                                text: resolution_name(resolution),
                                is_on: limits.allowed_resolutions.contains(&resolution),
                                onclick: move |()| {
                                    let mut next = known.peek().clone();
                                    next.toggle_resolution(resolution);
                                    onchange.call(next);
                                },
                            }
                        }
                    }
                }
                div {
                    div { class: "text-xs text-txt-secondary mb-1.5", {texts.get("admin:streaming.quality.framerates")} }
                    div { class: "flex flex-wrap gap-1.5",
                        for framerate in FRAMERATES.iter().copied() {
                            Pill {
                                key: "{framerate}",
                                text: framerate_name(texts, framerate),
                                is_on: limits.allowed_framerates.contains(&framerate),
                                onclick: move |()| {
                                    let mut next = known.peek().clone();
                                    next.toggle_framerate(framerate);
                                    onchange.call(next);
                                },
                            }
                        }
                    }
                }
            }
        }
    }
}
