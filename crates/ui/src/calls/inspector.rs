//! How the connections of the call do, in numbers.

use std::time::Duration;

use dioxus::prelude::*;
use veyvox_call::{
    engine::HeldBack,
    inspection::{Band, Flow, Inspection, Processor},
    session::{Connection, Session},
};
use veyvox_client::time::sleep;
use veyvox_client::world::World;
use veyvox_domain::ids::UserId;
use veyvox_locale::Formats;
use veyvox_protocol::media::Source;

use super::{use_call, use_inspection, use_phone};
use crate::{
    account::use_view,
    host::use_host,
    layers::{Align, At, Floating, Handle, Side},
    texts::{Texts, use_texts},
};

/// Where a number would be that nobody knows.
const NOTHING: &str = "—";
/// How long it is said that something was copied.
const COPIED: Duration = Duration::from_secs(2);

const fn color(band: Band) -> &'static str {
    match band {
        Band::Good => "text-status-online",
        Band::Fair => "text-status-idle",
        Band::Bad => "text-txt-danger",
    }
}

/// From ten megabits on nobody wants to know a tenth.
fn speed(texts: Texts, kbps: f64) -> String {
    const FAST: f64 = 10_000.0;
    texts.speed(if kbps >= FAST {
        (kbps / 1000.0).round() * 1000.0
    } else {
        kbps
    })
}

const fn source_text(source: Source) -> &'static str {
    match source {
        Source::Microphone => "voice:connectionInfo.source.microphone",
        Source::Camera => "voice:connectionInfo.source.camera",
        Source::Screen => "voice:connectionInfo.source.screen",
        Source::ScreenAudio => "voice:connectionInfo.source.screenAudio",
    }
}

const fn processor_text(processor: Processor) -> &'static str {
    match processor {
        Processor::Hardware => "voice:connectionInfo.acceleration.hardware",
        Processor::Software => "voice:connectionInfo.acceleration.software",
        Processor::Unknown => "voice:connectionInfo.acceleration.unknown",
    }
}

const fn limit_text(why: HeldBack) -> &'static str {
    match why {
        HeldBack::Cpu => "voice:connectionInfo.limitation.cpu",
        HeldBack::Bandwidth => "voice:connectionInfo.limitation.bandwidth",
        HeldBack::Other => "voice:connectionInfo.limitation.other",
    }
}

#[component]
fn Row(
    label: String,
    #[props(!optional)] value: Option<String>,
    #[props(default = "text-txt-secondary")] color: &'static str,
) -> Element {
    rsx! {
        div { class: "flex items-center justify-between py-[3px]",
            span { class: "text-[12px] text-txt-tertiary", {label} }
            span { class: "text-[12px] font-medium {color}", {value.unwrap_or_else(|| NOTHING.to_owned())} }
        }
    }
}

#[component]
fn Heading(title: String) -> Element {
    rsx! {
        div { class: "text-[10px] font-bold text-txt-tertiary uppercase tracking-wider pt-1 pb-[2px]",
            {title}
        }
    }
}

#[component]
fn Line() -> Element {
    rsx! {
        div { class: "border-t border-border-soft my-1" }
    }
}

/// One thing that is sent or received.
#[component]
fn FlowRow(flow: Flow) -> Element {
    let texts = use_texts();
    let user = flow.user_id;
    let name = use_view(name_of(user));
    let source = texts.get(source_text(flow.source));
    let label = if user.is_some() {
        let name = name
            .flatten()
            .unwrap_or_else(|| texts.get("voice:connectionInfo.remoteParticipant"));
        format!("{name} {source} ↓")
    } else {
        format!("{source} ↑")
    };
    let (left, right) = flow.pictures.as_ref().map_or_default(|film| {
        let size = film.size.map(|(width, height)| format!("{width}×{height}"));
        let rate = film.rate.map(|rate| format!("@{rate}"));
        let codec = if user.is_none() {
            film.codec_name.clone()
        } else {
            let is_known = film.runs_on != Processor::Unknown || film.codec_name.is_some();
            is_known.then(|| texts.get(processor_text(film.runs_on)))
        };
        let limit = film.held_back.map(|why| texts.get(limit_text(why)));
        (together([size, rate], " "), together([codec, limit], " · "))
    });
    rsx! {
        div { class: "py-[3px]",
            div { class: "flex items-center justify-between",
                span { class: "text-[12px] text-txt-tertiary truncate mr-2", {label} }
                span { class: "flex gap-2 text-[12px] font-medium text-txt-secondary whitespace-nowrap",
                    span { {speed(texts, flow.kbps)} }
                    if let Some(codec) = flow.codec {
                        span { class: "text-txt-tertiary", {codec} }
                    }
                }
            }
            if !(left.is_empty() && right.is_empty()) {
                div { class: "flex items-center justify-between pl-3 text-[11px] text-txt-tertiary",
                    span { {left} }
                    span { {right} }
                }
            }
        }
    }
}

fn together(parts: [Option<String>; 2], between: &str) -> String {
    let parts: Vec<String> = parts.into_iter().flatten().collect();
    parts.join(between)
}

fn name_of(user: Option<UserId>) -> impl FnMut(&World) -> Option<String> {
    move |world| Some(world.person(user?)?.shown_name().to_owned())
}

/// Next to what opened it, for as long as somebody looks.
#[component]
pub(crate) fn ConnectionInfo(at: Handle, onclose: Callback<()>) -> Element {
    let texts = use_texts();
    let seen = use_inspection();
    let is_in_call = use_call(|session| session.connection() != Connection::None);
    let empty = "text-[12px] text-txt-tertiary py-2 text-center";
    rsx! {
        Floating {
            at: At::Element(at),
            side: Side::Above,
            align: Align::Center,
            gap: 12.0,
            ondismiss: onclose,
            div {
                role: "dialog",
                "aria-label": texts.get("voice:connectionInfo.title"),
                class: "w-[300px] glass rounded-lg overflow-hidden",
                div { class: "px-3 py-2 border-b border-border-hard",
                    span { class: "text-[14px] font-bold text-txt-primary",
                        {texts.get("voice:connectionInfo.title")}
                    }
                }
                div { class: "px-3 py-2 max-h-[calc(100vh-56px)] overflow-y-auto scrollbar-thin",
                    if !is_in_call {
                        div { class: empty, {texts.get("voice:connectionInfo.notConnected")} }
                    } else if let Some(seen) = seen() {
                        Numbers { seen }
                    } else {
                        div { class: empty, {texts.get("voice:connectionInfo.gathering")} }
                    }
                    Recorder { is_in_call }
                }
            }
        }
    }
}

#[component]
fn Numbers(seen: Inspection) -> Element {
    let texts = use_texts();
    let network = |name: &str| texts.get(&format!("voice:connectionInfo.network.{name}"));
    let heading = |name: &str| texts.get(&format!("voice:connectionInfo.section.{name}"));
    let way = &seen.way;
    let ping = way.round_trip_ms;
    let protocol = way.protocol.as_ref().map(|protocol| match &way.kind {
        Some(kind) => format!("{protocol} ({kind})"),
        None => protocol.clone(),
    });
    let unknown = "text-txt-secondary";
    let (films, sounds): (Vec<_>, Vec<_>) = seen
        .streams
        .iter()
        .cloned()
        .partition(|flow| flow.pictures.is_some());
    rsx! {
        Heading { title: heading("network") }
        Row {
            label: network("ping"),
            value: ping.map(|ms| texts.milliseconds(ms.into())),
            color: ping.map_or(unknown, |ms| color(Band::of_round_trip(ms))),
        }
        Row {
            label: network("packetLoss"),
            value: seen
                .lost_percent
                .map(|lost| {
                    texts.fill("common:units.percent", &[("value", &texts.tenths(lost))])
                }),
            color: seen.lost_percent.map_or(unknown, |lost| color(Band::of_loss(lost))),
        }
        Row {
            label: network("jitter"),
            value: seen.jitter_ms.map(|ms| texts.milliseconds(ms.into())),
            color: seen.jitter_ms.map_or(unknown, |ms| color(Band::of_jitter(ms))),
        }
        Row { label: network("server"), value: way.address.clone() }
        Row { label: network("protocol"), value: protocol }
        if !sounds.is_empty() {
            Line {}
            Heading { title: heading("audio") }
            for flow in sounds {
                FlowRow { key: "{flow.ssrc}", flow }
            }
        }
        if !films.is_empty() {
            Line {}
            Heading { title: heading("video") }
            if let Some(share) = seen.screen_of(None) {
                OwnShare { share: share.clone() }
            }
            for flow in films {
                FlowRow { key: "{flow.ssrc}", flow }
            }
        }
    }
}

/// How the own screen is encoded.
#[component]
fn OwnShare(share: Flow) -> Element {
    let texts = use_texts();
    let requested = use_call(|session| session.settings().screen.codec);
    let label = |name: &str| texts.get(&format!("voice:connectionInfo.video.{name}"));
    let film = share.pictures.unwrap_or_default();
    let rows = [
        ("qpDelta", film.quantizers),
        ("nackDelta", film.nacks.map(u64::from)),
        ("pliDelta", film.plis.map(u64::from)),
    ];
    let took = film.codec_ms.map(|ms| {
        // The unit has its place in every language, and a time that short wants its tenth.
        texts.fill("common:units.ms", &[("value", &texts.tenths(ms))])
    });
    rsx! {
        Row {
            label: label("requestedCodec"),
            value: Some(format!("{requested:?}").to_uppercase()),
        }
        Row { label: label("negotiatedCodec"), value: share.codec }
        if let Some(name) = film.codec_name {
            Row { label: label("encoderImplementation"), value: Some(name) }
        }
        Row {
            label: label("acceleration"),
            value: Some(texts.get(processor_text(film.runs_on))),
        }
        Row { label: label("encodeTime"), value: took }
        for (name , count) in rows {
            Row {
                key: "{name}",
                label: label(name),
                value: count.map(|count| count.to_string()),
            }
        }
    }
}

const BUTTON: &str = "px-2 py-1 rounded text-[12px] font-medium bg-surface-base text-txt-secondary hover:bg-interactive-hover hover:text-txt-primary transition-colors touch:min-h-10";

/// Notes what is seen here while a game is played and this is closed.
#[component]
fn Recorder(is_in_call: bool) -> Element {
    let texts = use_texts();
    let host = use_host();
    let phone = use_phone();
    let seconds = phone.recording_seconds();
    let result = phone.recorded();
    let mut is_copied = use_signal(|| false);
    let text = |name: &str| texts.get(&format!("voice:connectionInfo.recorder.{name}"));
    if !is_in_call && result.read().is_none() {
        return rsx! {};
    }
    rsx! {
        Line {}
        Heading { title: text("title") }
        p { class: "text-[11px] text-txt-tertiary leading-tight pb-2", {text("hint")} }
        div { class: "flex flex-wrap gap-2 pb-1",
            if let Some(seconds) = seconds {
                button {
                    r#type: "button",
                    class: BUTTON,
                    onclick: move |_| phone.stop_recording(),
                    {
                        texts
                            .fill(
                                "voice:connectionInfo.recorder.stop",
                                &[("time", &Formats::duration(seconds))],
                            )
                    }
                }
            } else if is_in_call {
                button {
                    r#type: "button",
                    class: BUTTON,
                    onclick: move |_| phone.start_recording(),
                    {text("start")}
                }
            }
            if result.read().is_some() {
                button {
                    r#type: "button",
                    class: BUTTON,
                    onclick: move |_| {
                        if let Some(result) = result.peek().clone() {
                            host.copy(result);
                            is_copied.set(true);
                            spawn(async move {
                                sleep(COPIED).await;
                                is_copied.set(false);
                            });
                        }
                    },
                    if is_copied() {
                        {texts.get("common:actions.copied")}
                    } else {
                        {text("copy")}
                    }
                }
            }
        }
    }
}

/// The colour of a connection icon.
pub(crate) fn quality_color(session: &Session) -> Option<&'static str> {
    use veyvox_call::session::Quality;
    match session.quality() {
        Quality::Excellent | Quality::Good => Some("text-status-online"),
        Quality::Poor => Some("text-status-idle"),
        Quality::Lost => Some("text-txt-danger"),
        Quality::Unknown => None,
    }
}
