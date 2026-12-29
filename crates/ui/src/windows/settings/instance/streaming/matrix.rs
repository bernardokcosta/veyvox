//! The table of bitrates. Each can be changed, or all of them at once.

use dioxus::prelude::*;

use super::{
    bitrate_name,
    bitrates::{Bitrates, Cell, from_megabits, in_megabits, usual},
    draft::Draft,
    framerate_name, lines_name,
};
use crate::{
    parts::{OWN_LINE, Slider},
    texts::use_texts,
    windows::settings::instance::parts::{BOX, Label},
};

#[component]
pub(super) fn Matrix(now: Draft, onchange: Callback<Draft>) -> Element {
    let texts = use_texts();
    let known = use_memo(use_reactive!(|now| now));
    let mut factor = use_signal(|| 1.0_f64);
    // What the slider began with, as long as it moves.
    let mut before = use_signal(|| None::<Bitrates>);
    let put = use_callback(move |bitrates: Bitrates| {
        let now = known.peek().clone();
        onchange.call(Draft { bitrates, ..now });
    });
    let scale = move |by: f64| {
        let first = before.peek().clone();
        let first = first.unwrap_or_else(|| known.peek().bitrates.clone());
        factor.set(by);
        put.call(first.times(by));
        before.set(Some(first));
    };
    let now = known();
    let framerates = now.limits.allowed_framerates.clone();
    rsx! {
        div {
            Label { text: texts.get("admin:streaming.matrix.label") }
            p { class: "text-xs text-txt-tertiary mb-2", {texts.get("admin:streaming.matrix.description")} }
            div { class: "{BOX} space-y-4",
                div {
                    div { class: "flex items-center justify-between mb-1.5",
                        div { class: "text-xs text-txt-secondary", {texts.get("admin:streaming.matrix.scaleAll")} }
                        div { class: "text-xs text-txt-tertiary font-mono", "×{factor:.2}" }
                    }
                    div { class: OWN_LINE,
                        Slider {
                            value: factor(),
                            min: 0.5,
                            max: 2.0,
                            step: 0.05,
                            name: texts.get("admin:streaming.matrix.scaleAll"),
                            onchange: scale,
                            ondone: move |_| {
                                before.set(None);
                                factor.set(1.0);
                            },
                        }
                    }
                    div { class: "text-[10px] text-txt-tertiary mt-0.5", {texts.get("admin:streaming.matrix.scaleHint")} }
                }
                table { class: "w-full text-xs",
                    thead {
                        tr {
                            th { class: "text-left text-txt-tertiary font-normal pb-1.5 pr-2" }
                            for framerate in framerates.clone() {
                                th {
                                    key: "{framerate}",
                                    class: "text-center text-txt-tertiary font-normal pb-1.5 px-1 min-w-[52px]",
                                    {framerate_name(texts, framerate)}
                                }
                            }
                        }
                    }
                    tbody {
                        for lines in now.lines() {
                            tr { key: "{lines}",
                                td { class: "text-txt-secondary font-medium pr-2 py-0.5", {lines_name(lines)} }
                                for framerate in framerates.clone() {
                                    td { key: "{framerate}", class: "px-1 py-0.5",
                                        Bitrate {
                                            cell: (lines, framerate),
                                            kbps: now.bitrates.get((lines, framerate)),
                                            most: now.limits.max_bitrate_kbps,
                                            onchange: move |kbps| {
                                                let mut bitrates = known.peek().bitrates.clone();
                                                bitrates.set((lines, framerate), kbps);
                                                put.call(bitrates);
                                            },
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if !now.bitrates.is_usual() {
                    button {
                        r#type: "button",
                        class: "text-[11px] text-accent-primary hover:text-accent-lavender transition-colors",
                        onclick: move |_| put.call(Bitrates::of(None)),
                        {texts.get("admin:streaming.matrix.resetAll")}
                    }
                }
            }
        }
    }
}

/// One bitrate, in Mbit/s. Pressed, it is a field.
#[component]
fn Bitrate(cell: Cell, kbps: u32, most: i64, onchange: Callback<u32>) -> Element {
    let texts = use_texts();
    let mut typed = use_signal(|| None::<String>);
    let is_usual = kbps == usual(cell);
    // Leaving the field keeps what is in it, unless Escape came first.
    let keep = use_callback(move |()| {
        let text = typed.write().take();
        if let Some(kbps) = text.and_then(|text| from_megabits(&text)) {
            onchange.call(kbps);
        }
    });
    if let Some(text) = typed() {
        return rsx! {
            input {
                class: "input-standard w-full px-1.5 py-0.5 text-xs text-center",
                r#type: "text",
                value: text,
                "aria-label": texts.get("admin:streaming.matrix.cellEdit"),
                onmounted: move |event| async move {
                    if let Err(error) = event.set_focus(true).await {
                        tracing::debug!(%error, "cannot begin in a field");
                    }
                },
                oninput: move |event| typed.set(Some(event.value())),
                onblur: move |_| keep.call(()),
                onkeydown: move |event| {
                    match event.key() {
                        Key::Named(NamedKey::Enter) => keep.call(()),
                        Key::Named(NamedKey::Escape) => {
                            event.stop_propagation();
                            typed.set(None);
                        }
                        _ => {}
                    }
                },
            }
        };
    }
    let color = if i64::from(kbps) > most {
        "bg-accent-amber/10 text-accent-amber"
    } else if is_usual {
        "text-txt-secondary hover:bg-interactive-hover"
    } else {
        "bg-accent-primary/10 text-accent-primary"
    };
    let title = if is_usual {
        texts.get("admin:streaming.matrix.cellEdit")
    } else {
        let usual = bitrate_name(texts, i64::from(usual(cell)));
        texts.fill("admin:streaming.matrix.cellDefault", &[("value", &usual)])
    };
    rsx! {
        button {
            r#type: "button",
            class: "w-full px-1.5 py-0.5 rounded text-center transition-colors {color} touch:min-h-10",
            title,
            onclick: move |_| typed.set(Some(in_megabits(kbps))),
            {in_megabits(kbps)}
            if !is_usual {
                span {
                    class: "ml-1 text-[10px] text-txt-tertiary hover:text-txt-danger cursor-pointer",
                    onclick: move |event| {
                        event.stop_propagation();
                        onchange.call(usual(cell));
                    },
                    "×"
                }
            }
        }
    }
}
