//! How the own screen is shared: chosen before a share begins, and while it goes on.

use dioxus::prelude::*;
use veyvox_call::{
    engine::Codec,
    quality::{ScreenChoice, ScreenCodec, ScreenMode, ScreenPlan},
    session::{Session, SoundState},
};
use veyvox_protocol::admin::{Resolution, StreamingLimits};

use super::{use_call, use_phone};
use crate::{
    layers::{Align, At, Floating, Handle, Side},
    parts::{Drawn, Slider, Toggle},
    texts::{Texts, use_texts},
};

/// Whether what is heard on this device can go with its screen.
const HEARS_SYSTEM: bool = !cfg!(target_os = "android");
const BITS: f64 = 1000.0;
const NOTE: &str = "text-[12px] leading-snug text-txt-tertiary mt-1";
const LABEL: &str = "text-[13px] font-medium text-txt-primary";
const MORE: &str = "M6 9l6 6 6-6";
const STOP: &str = "M21 3H3c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h7v2H8v2h8v-2h-2v-2h7c1.1 0 2-.9 2-2V5c0-1.1-.9-2-2-2zm0 14H3V5h18v12z";

/// What it all comes to: "1080p 60fps", the codec and the speed. And that it is less than it
/// could be, if that is so.
#[component]
pub(crate) fn QualitySummary() -> Element {
    let texts = use_texts();
    let (plan, is_reduced) = use_call(|session| {
        let is_reduced = session.most_framerate().is_some();
        (session.share_plan(), is_reduced)
    });
    let codec = match plan.codec {
        Codec::H265 => "H.265",
        Codec::H264 => "H.264",
        Codec::Vp9 => "VP9",
        _ => "",
    };
    rsx! {
        div { class: "min-w-0 text-[12px] text-txt-tertiary",
            div { class: "flex flex-wrap items-baseline gap-x-3",
                span { class: "text-[13px] font-semibold text-txt-primary", {size_and_rate(texts, &plan)} }
                span { {codec} }
                span { {texts.speed(kbps(&plan))} }
            }
            if is_reduced {
                div { class: "mt-0.5 text-txt-warning", {texts.get("voice:streamSettings.reduced")} }
            }
        }
    }
}

/// "1080p 60fps".
pub(super) fn size_and_rate(texts: Texts, plan: &ScreenPlan) -> String {
    let fps = plan.capture.framerate;
    match plan.capture.size {
        Some((_, height)) => texts.fill(
            "voice:stream.qualityValue",
            &[("height", &height), ("fps", &fps)],
        ),
        None => format!("{} {fps}fps", lines(Resolution::Native)),
    }
}

fn kbps(plan: &ScreenPlan) -> f64 {
    f64::from(plan.full.max_bitrate) / BITS
}

fn lines(height: Resolution) -> String {
    match height {
        Resolution::Lines(2160) => "4K".to_owned(),
        Resolution::Lines(lines) => format!("{lines}p"),
        Resolution::Native => "Native".to_owned(),
    }
}

const fn codec_text(codec: ScreenCodec) -> &'static str {
    match codec {
        ScreenCodec::Auto => "voice:streamSettings.codecOption.auto",
        ScreenCodec::Vp9 => "voice:streamSettings.codecOption.vp9",
        ScreenCodec::H264 => "voice:streamSettings.codecOption.h264",
        ScreenCodec::H265 => "voice:streamSettings.codecOption.h265",
    }
}

/// One of a few things, of which one is chosen.
#[component]
fn Pill(is_on: bool, onclick: Callback<()>, children: Element) -> Element {
    rsx! {
        button {
            r#type: "button",
            "aria-pressed": "{is_on}",
            class: "flex-auto min-w-[44px] h-8 px-2 rounded-lg text-[13px] font-medium whitespace-nowrap transition-colors cursor-pointer select-none touch:min-h-10",
            class: if is_on { "bg-accent-primary text-white" } else { "bg-tint/[0.06] text-txt-secondary hover:bg-tint/[0.1] hover:text-txt-primary" },
            onclick: move |_| onclick.call(()),
            {children}
        }
    }
}

#[component]
fn Named(title: String, children: Element) -> Element {
    rsx! {
        div {
            div { class: "{LABEL} mb-1.5", {title} }
            {children}
        }
    }
}

/// Whether the app decides about everything that makes a share look good.
fn is_automatic(choice: ScreenChoice) -> bool {
    choice == all_automatic(choice)
}

/// Leaves everything to the app that makes a share look good. What is heard, and whether it is
/// SDR, is no quality.
fn all_automatic(choice: ScreenChoice) -> ScreenChoice {
    ScreenChoice {
        share_audio: choice.share_audio,
        force_sdr: choice.force_sdr,
        ..ScreenChoice::default()
    }
}

/// Everything that can be chosen of a share: how large and how smooth, and the rest for those
/// who look for it. It shows what the server makes of the choice, and never keeps that:
/// another server may allow more.
#[component]
pub(crate) fn QualityControls() -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let mut has_more = use_signal(|| false);
    let (choice, limits) =
        use_call(|session| (session.settings().screen, session.limits().clone()));
    let fitted = choice.fitted(&limits);
    let change = move |change: &dyn Fn(&mut ScreenChoice)| {
        phone.set(|settings| change(&mut settings.screen));
    };
    let title = |name: &str| texts.get(&format!("voice:streamSettings.{name}"));
    let mut heights = limits.allowed_resolutions.clone();
    heights.reverse();
    let mut rates = limits.allowed_framerates.clone();
    rates.reverse();
    rsx! {
        div { class: "flex flex-col gap-4",
            Named { title: title("resolution"),
                div { class: "flex flex-wrap gap-1.5",
                    Pill {
                        is_on: fitted.height.is_none(),
                        onclick: move |()| change(&|it| it.height = None),
                        {title("auto")}
                    }
                    for (index , height) in heights.into_iter().enumerate() {
                        Pill {
                            key: "{index}",
                            is_on: fitted.height == Some(height),
                            onclick: move |()| change(&|it| it.height = Some(height)),
                            {lines(height)}
                        }
                    }
                }
                if fitted.height.is_none() {
                    div { class: NOTE, {title("autoNote")} }
                }
            }
            Named { title: title("frameRate"),
                div { class: "flex flex-wrap gap-1.5",
                    Pill {
                        is_on: fitted.fps.is_none(),
                        onclick: move |()| change(&|it| it.fps = None),
                        {title("auto")}
                    }
                    for fps in rates {
                        Pill {
                            key: "{fps}",
                            is_on: fitted.fps == Some(fps),
                            onclick: move |()| change(&|it| it.fps = Some(fps)),
                            "{fps}"
                        }
                    }
                }
            }
            if HEARS_SYSTEM {
                SystemSound { is_wanted: choice.share_audio }
            }
            div { class: "border-t border-tint/[0.06] pt-2",
                div { class: "flex items-center justify-between gap-3 min-h-8",
                    button {
                        r#type: "button",
                        "aria-expanded": "{has_more()}",
                        class: "flex items-center gap-1.5 text-[13px] font-medium text-txt-secondary hover:text-txt-primary transition-colors touch:min-h-10",
                        onclick: move |_| has_more.toggle(),
                        span {
                            class: "flex-shrink-0 transition-transform",
                            class: if has_more() { "rotate-180" },
                            Drawn { shape: MORE, size: 16 }
                        }
                        {title("advanced")}
                    }
                    if !is_automatic(choice) {
                        button {
                            r#type: "button",
                            class: "text-[12px] font-medium text-accent-primary hover:underline text-right touch:min-h-10",
                            onclick: move |_| change(&|it| *it = all_automatic(*it)),
                            {title("allAutomatic")}
                        }
                    }
                }
                if has_more() {
                    Advanced { choice, limits }
                }
            }
        }
    }
}

/// What nobody should have to choose.
#[component]
fn Advanced(choice: ScreenChoice, limits: StreamingLimits) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let title = |name: &str| texts.get(&format!("voice:streamSettings.{name}"));
    let modes = [
        (ScreenMode::Gaming, "voice:streamSettings.mode.gaming"),
        (ScreenMode::Text, "voice:streamSettings.mode.text"),
    ];
    let custom = choice.fitted(&limits).custom_bitrate_kbps;
    rsx! {
        div { class: "flex flex-col gap-4 pt-3",
            Named { title: title("contentMode"),
                div { class: "flex gap-1.5",
                    for (mode , text) in modes {
                        Pill {
                            key: "{text}",
                            is_on: choice.mode == mode,
                            onclick: move |()| phone.set(|settings| settings.screen.mode = mode),
                            {texts.get(text)}
                        }
                    }
                }
            }
            Named { title: title("codec"),
                Codecs { chosen: choice.codec }
            }
            Named { title: title("bitrate"),
                Bitrate { custom, limits }
            }
            ForceSdr { is_wanted: choice.force_sdr }
        }
    }
}

#[component]
fn Codecs(chosen: ScreenCodec) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let all = [
        ScreenCodec::Auto,
        ScreenCodec::H265,
        ScreenCodec::H264,
        ScreenCodec::Vp9,
    ];
    rsx! {
        div { class: "flex flex-wrap gap-1.5",
            for codec in all {
                Pill {
                    key: "{codec_text(codec)}",
                    is_on: chosen == codec,
                    onclick: move |()| phone.set(|settings| settings.screen.codec = codec),
                    {texts.get(codec_text(codec))}
                }
            }
        }
    }
}

/// Automatic, or a number on a line.
#[component]
fn Bitrate(#[props(!optional)] custom: Option<i64>, limits: StreamingLimits) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let plan = use_call(Session::share_plan);
    if !limits.allow_custom_bitrate {
        return rsx! {
            div {
                div { class: "text-[12px] text-txt-secondary font-medium", {texts.speed(kbps(&plan))} }
                div { class: NOTE, {texts.get("voice:streamSettings.customBitrateDisabled")} }
            }
        };
    }
    let choose = move |kbps: Option<i64>| {
        phone.set(|settings| settings.screen.custom_bitrate_kbps = kbps);
    };
    rsx! {
        div { class: "flex gap-1.5",
            Pill { is_on: custom.is_none(), onclick: move |()| choose(None),
                {texts.get("voice:streamSettings.auto")}
            }
            Pill {
                is_on: custom.is_some(),
                // It begins with what automatic is now, so that nothing changes yet.
                onclick: move |()| {
                    if custom.is_none() {
                        choose(Some(i64::from(plan.full.max_bitrate) / 1000));
                    }
                },
                {texts.get("voice:streamSettings.custom")}
            }
        }
        if let Some(custom) = custom {
            div { class: "flex items-center gap-2 mt-2",
                Slider {
                    value: number(custom),
                    min: number(limits.min_bitrate_kbps),
                    max: number(limits.max_bitrate_kbps),
                    step: number(limits.bitrate_step_kbps),
                    name: texts.get("voice:streamSettings.bitrate"),
                    class: "flex-1 min-w-0",
                    onchange: move |kbps: f64| choose(Some(whole(kbps))),
                }
                span { class: "text-[12px] font-medium text-txt-primary min-w-[64px] flex-shrink-0 text-right",
                    {texts.speed(number(custom))}
                }
            }
        }
    }
}

#[expect(clippy::cast_precision_loss, reason = "a speed, which is far smaller")]
const fn number(kbps: i64) -> f64 {
    kbps as f64
}

#[expect(clippy::cast_possible_truncation, reason = "it is between two limits")]
fn whole(kbps: f64) -> i64 {
    kbps.round() as i64
}

/// A switch with its name and a line about it.
#[component]
fn Switch(
    title: String,
    is_on: bool,
    is_off_limits: bool,
    onchange: Callback<bool>,
    children: Element,
) -> Element {
    rsx! {
        div { class: "flex items-start justify-between gap-4",
            div { class: "min-w-0 flex-1 pt-0.5",
                div { class: LABEL, {title.clone()} }
                {children}
            }
            Toggle { is_on, is_off_limits, name: title, onchange }
        }
    }
}

/// It counts from the moment a screen is captured, so it cannot change while one is shared.
#[component]
fn ForceSdr(is_wanted: bool) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let is_sharing = use_call(Session::is_sharing);
    use_hook(|| phone.ask_for_devices());
    let can = phone.devices().read().makes_sdr;
    let note = match (is_sharing, can) {
        (true, _) => "voice:streamSettings.forceSdrRestart",
        (false, None) => "common:states.loading",
        (false, Some(true)) => "voice:streamSettings.forceSdrNote",
        (false, Some(false)) => "voice:streamSettings.forceSdrUnavailable",
    };
    rsx! {
        Switch {
            title: texts.get("voice:streamSettings.forceSdr"),
            is_on: is_wanted && can == Some(true),
            is_off_limits: is_sharing || can != Some(true),
            onchange: move |is_on| phone.set(|settings| settings.screen.force_sdr = is_on),
            div { class: NOTE, {texts.get(note)} }
        }
    }
}

/// What is heard on this computer. While something is shared it shows whether it is really
/// sent.
#[component]
fn SystemSound(is_wanted: bool) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let (is_sharing, sound) = use_call(|session| (session.is_sharing(), session.screen_sound()));
    let is_starting = is_sharing && sound == SoundState::Starting;
    let is_on = if is_sharing {
        sound != SoundState::Off
    } else {
        is_wanted
    };
    let note = if is_starting {
        Some("voice:streamSettings.systemAudioAdding")
    } else if !is_on {
        None
    } else if cfg!(target_family = "wasm") {
        // Not every browser leaves out what the page plays.
        Some("voice:streamSettings.chromeEchoNote")
    } else if cfg!(target_os = "macos") {
        Some("voice:streamSettings.systemAudioNote.excludedMac")
    } else {
        Some("voice:streamSettings.systemAudioNote.excluded")
    };
    rsx! {
        Switch {
            title: texts.get("voice:streamSettings.systemAudio"),
            is_on,
            is_off_limits: is_starting,
            onchange: move |is_on| phone.set(|settings| settings.screen.share_audio = is_on),
            if let Some(note) = note {
                div {
                    class: if cfg!(target_family = "wasm") { "text-[12px] leading-snug text-txt-warning mt-1" } else { NOTE },
                    {texts.get(note)}
                }
            }
        }
    }
}

/// How the share that goes on is sent, next to what opened it.
#[component]
pub(crate) fn ShareSettings(
    at: Handle,
    /// Whether it can be ended from here too.
    #[props(default)]
    can_stop: bool,
    onclose: Callback<()>,
) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let is_sharing = use_call(Session::is_sharing);
    // It can end without this: the shared window was closed, or a key was pressed.
    use_effect(use_reactive!(|is_sharing| if !is_sharing {
        onclose.call(());
    }));
    rsx! {
        Floating {
            at: At::Element(at),
            side: Side::Above,
            align: Align::Center,
            gap: 12.0,
            ondismiss: onclose,
            div {
                role: "dialog",
                "aria-label": texts.get("voice:streamSettings.title"),
                class: "w-[320px] max-h-[calc(100vh-24px)] glass rounded-lg overflow-y-auto scrollbar-thin",
                div { class: "px-4 pt-3.5 pb-3 border-b border-tint/[0.06]",
                    div { class: "text-[14px] font-semibold text-txt-primary mb-1",
                        {texts.get("voice:streamSettings.title")}
                    }
                    QualitySummary {}
                }
                div { class: "px-4 py-3.5", QualityControls {} }
                if can_stop {
                    div { class: "px-4 pb-4",
                        button {
                            r#type: "button",
                            class: "w-full flex items-center justify-center gap-2 px-3 py-2 rounded-lg bg-accent-rose hover:bg-accent-rose/80 text-on-accent text-[13px] font-semibold transition-colors touch:min-h-10",
                            onclick: move |_| {
                                onclose.call(());
                                phone.act(Session::stop_sharing);
                            },
                            svg {
                                class: "flex-shrink-0",
                                width: "16",
                                height: "16",
                                view_box: "0 0 24 24",
                                fill: "currentColor",
                                path { d: STOP }
                                line {
                                    x1: "4",
                                    y1: "4",
                                    x2: "20",
                                    y2: "20",
                                    stroke: "currentColor",
                                    stroke_width: "2",
                                    stroke_linecap: "round",
                                }
                            }
                            {texts.get("voice:controls.stopSharing")}
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaving_it_to_the_app_keeps_what_is_no_quality() {
        let chosen = ScreenChoice {
            height: Some(Resolution::Lines(720)),
            fps: Some(30),
            custom_bitrate_kbps: Some(9_000),
            codec: ScreenCodec::Vp9,
            share_audio: true,
            force_sdr: true,
            mode: ScreenMode::Text,
        };

        let automatic = all_automatic(chosen);

        let expected = ScreenChoice {
            share_audio: true,
            force_sdr: true,
            ..ScreenChoice::default()
        };
        assert_eq!(automatic, expected);
        assert!(is_automatic(automatic) && !is_automatic(chosen));
    }
}
