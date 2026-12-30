//! The picture of a sound, and which part of it is selected.
//!
//! An end is dragged to cut there, the middle to move the selection, and anywhere else
//! begins another one.

use std::{fmt::Write as _, rc::Rc};

use dioxus::{html::geometry::PixelsVector2D, prelude::*};

use super::{
    clip::Clip,
    marks::{MINUS, PLUS},
    trim::{Edge, Grab, Limits, Selection, ticks},
};
use crate::{
    layers::{Corner, Dragging},
    layout::use_layout,
    measure,
    parts::Icon,
    texts::use_texts,
};

/// How many seconds are seen at the closest.
const CLOSEST: f64 = 2.0;
const LARGEST: u32 = 64;
/// Bars across what is seen, and how wide that is about.
const WINDOW: (usize, f64) = (180, 800.0);
const PHONE: (usize, f64) = (80, 320.0);
/// How far two times under the picture are apart, if it is so wide.
const GAP: f64 = 64.0;
/// How far an arrow key goes, in seconds, and with shift.
const STEP: f64 = 0.1;
const LARGE_STEP: f64 = 1.0;
const ROUND: &str = "w-8 h-8 flex items-center justify-center rounded-lg text-txt-secondary enabled:hover:bg-interactive-hover enabled:hover:text-txt-primary disabled:opacity-40 transition-colors touch:w-10 touch:h-10";

/// The bars as one shape, each one wide and in a height of 100.
fn shape(peaks: &[f32], volume: f32) -> String {
    let mut shape = String::with_capacity(peaks.len() * 32);
    for (at, peak) in peaks.iter().enumerate() {
        let height = (peak * volume * 100.0).clamp(3.0, 100.0);
        let top = (100.0 - height) / 2.0;
        // Writing to a text cannot fail.
        let _ = write!(shape, "M{at}.2 {top:.2}h.6v{height:.2}h-.6z");
    }
    shape
}

#[component]
pub(super) fn Waveform(
    clip: Clip,
    selection: ReadSignal<Selection>,
    limits: Limits,
    /// How many times as loud it will be. It looks as it will sound.
    volume: f32,
    is_off_limits: bool,
    /// Where it plays, while it does.
    playhead: ReadSignal<Option<f64>>,
    onchange: Callback<Selection>,
    /// Next to the buttons that make it larger.
    children: Element,
) -> Element {
    let texts = use_texts();
    let mut zoom = use_signal(|| 1_u32);
    let mut scroller = use_signal(|| None::<Rc<MountedData>>);
    let mut picture = use_signal(|| None::<Rc<MountedData>>);
    // What is dragged, and where the picture begins and how wide it is meanwhile.
    let mut grabbed = use_signal(|| None::<(Grab, f64, f64)>);
    let total = limits.total;
    let (across, width) = if use_layout().is_pocket() {
        PHONE
    } else {
        WINDOW
    };
    let peaks = use_memo(use_reactive!(
        |(clip, across)| clip.peaks(across * zoom() as usize)
    ));
    let bars = use_memo(use_reactive!(|volume| shape(&peaks.read(), volume)));
    // The selection stays in view when the picture gets another size. Moving it does not
    // scroll.
    use_effect(move || {
        let zoom = f64::from(zoom());
        let Some(scroller) = scroller.peek().clone() else {
            return;
        };
        let Selection { start, end } = *selection.peek();
        let middle = f64::midpoint(start, end) / total;
        spawn(async move {
            // Once it has its size.
            veyvox_client::time::sleep(crate::host::FRAME).await;
            if let Ok(around) = measure::around(&scroller).await {
                let seen = around.width();
                let left = (middle * seen * zoom - seen / 2.0).max(0.0);
                let place = PixelsVector2D::new(left, 0.0);
                let _ = scroller.scroll(place, ScrollBehavior::Instant).await;
            }
        });
    });
    let grab = move |event: MouseEvent, edge: Option<Edge>| {
        event.stop_propagation();
        if is_off_limits
            || event.trigger_button() != Some(dioxus::html::input_data::MouseButton::Primary)
        {
            return;
        }
        let x = measure::point(&event).x;
        let Some(picture) = picture.peek().clone() else {
            return;
        };
        spawn(async move {
            if let Ok(around) = measure::around(&picture).await {
                let (left, width) = (around.min_x(), around.width().max(1.0));
                let time = (x - left) / width * total;
                let grab =
                    edge.map_or_else(|| Grab::at(*selection.peek(), limits, time), Grab::Edge);
                grabbed.set(Some((grab, left, width)));
            }
        });
    };
    let follow = move |point: Corner| {
        let Some((grab, left, width)) = *grabbed.peek() else {
            return;
        };
        let time = ((point.x - left) / width).clamp(0.0, 1.0) * total;
        let now = *selection.peek();
        let next = grab.drag(now, limits, time);
        if next != now {
            onchange.call(next);
        }
    };
    let nudge = move |event: &KeyboardEvent, edge: Edge| {
        let direction = match event.key() {
            Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowDown) => -1.0,
            Key::Named(NamedKey::ArrowRight | NamedKey::ArrowUp) => 1.0,
            _ => return,
        };
        event.prevent_default();
        if is_off_limits {
            return;
        }
        let step = if event.modifiers().shift() {
            LARGE_STEP
        } else {
            STEP
        };
        let now = *selection.peek();
        let from = match edge {
            Edge::Start => now.start,
            Edge::End => now.end,
        };
        onchange.call(Grab::Edge(edge).drag(now, limits, from + direction * step));
    };

    let Selection { start, end } = selection();
    let percent = |time: f64| (time / total * 100.0).clamp(0.0, 100.0);
    let (from, length) = (percent(start), percent((end - start).max(0.0)));
    // The part that is selected shows the same picture through a hole.
    let hole = (length / 100.0).max(1e-6);
    let view = format!("0 0 {} 100", across * zoom() as usize);
    let can_go_closer = zoom() < LARGEST && total / f64::from(zoom()) > CLOSEST;
    let edges = [
        (Edge::Start, start, "voice:soundboard.start"),
        (Edge::End, end, "voice:soundboard.end"),
    ];
    let times = ticks(total, width * f64::from(zoom()), GAP);
    rsx! {
        div { class: "space-y-2",
            div {
                class: "rounded-xl bg-surface-input overflow-x-auto scrollbar-thin",
                onmounted: move |event| scroller.set(Some(event.data())),
                div { class: "px-4 pt-3 pb-2", style: "width:{zoom() * 100}%",
                    div {
                        role: "group",
                        "aria-label": texts.get("voice:soundboard.dragHint"),
                        dir: "ltr",
                        "data-drag": "",
                        class: "relative h-28 desktop:h-44 select-none",
                        class: if is_off_limits { "opacity-60" } else { "cursor-crosshair" },
                        onmounted: move |event| picture.set(Some(event.data())),
                        onmousedown: move |event| grab(event, None),
                        svg {
                            "aria-hidden": "true",
                            view_box: view.clone(),
                            preserve_aspect_ratio: "none",
                            class: "absolute inset-0 w-full h-full pointer-events-none text-txt-tertiary/40",
                            path { d: "{bars}", fill: "currentColor" }
                        }
                        div {
                            class: "absolute inset-y-0 overflow-hidden bg-accent-primary/10 cursor-grab",
                            style: "left:{from}%;width:{length}%",
                            svg {
                                "aria-hidden": "true",
                                view_box: view,
                                preserve_aspect_ratio: "none",
                                class: "absolute top-0 h-full pointer-events-none text-accent-primary",
                                style: "width:{100.0 / hole}%;left:{-from / hole}%",
                                path { d: "{bars}", fill: "currentColor" }
                            }
                        }
                        if let Some(time) = playhead() {
                            div {
                                "aria-hidden": "true",
                                class: "absolute inset-y-0 w-0.5 -ml-px bg-txt-primary pointer-events-none",
                                style: "left:{percent(time)}%",
                            }
                        }
                        for (edge , time , name) in edges {
                            div {
                                key: "{name}",
                                role: "slider",
                                tabindex: if is_off_limits { "-1" } else { "0" },
                                "aria-label": texts.get(name),
                                "aria-valuemin": "0",
                                "aria-valuemax": "{total}",
                                "aria-valuenow": "{time}",
                                "aria-valuetext": texts.fill("voice:soundboard.selection", &[("duration", &texts.hundredths(time))]),
                                class: "group absolute inset-y-0 w-4 -ml-2 z-10 flex items-center justify-center cursor-ew-resize outline-none touch:w-8 touch:-ml-4",
                                style: "left:{percent(time)}%",
                                onmousedown: move |event| grab(event, Some(edge)),
                                onkeydown: move |event| nudge(&event, edge),
                                span { class: "absolute inset-y-0 left-[7px] touch:left-[15px] w-0.5 bg-accent-primary" }
                                span { class: "relative w-2 h-7 rounded-full bg-accent-primary group-hover:bg-accent-primary-hover transition-colors" }
                            }
                        }
                    }
                    div { dir: "ltr", class: "relative h-4 mt-1 text-[11px] leading-4 tabular-nums text-txt-tertiary",
                        for time in times {
                            span {
                                key: "{time}",
                                class: "absolute",
                                class: if time > 0.0 { "-translate-x-1/2" },
                                style: "left:{percent(time)}%",
                                {texts.duration(time)}
                            }
                        }
                        span { class: "absolute right-0", {texts.duration(total)} }
                    }
                }
            }
            div { class: "flex items-center justify-between gap-3",
                div { class: "min-w-0 flex-1", {children} }
                div { class: "flex items-center shrink-0",
                    button {
                        r#type: "button",
                        disabled: zoom() <= 1,
                        title: texts.get("voice:soundboard.zoomOut"),
                        class: ROUND,
                        onclick: move |_| {
                            let next = (zoom() / 2).max(1);
                            zoom.set(next);
                        },
                        Icon { shape: MINUS, size: 18 }
                    }
                    button {
                        r#type: "button",
                        disabled: !can_go_closer,
                        title: texts.get("voice:soundboard.zoomIn"),
                        class: ROUND,
                        onclick: move |_| {
                            if can_go_closer {
                                zoom *= 2;
                            }
                        },
                        Icon { shape: PLUS, size: 18 }
                    }
                }
            }
        }
        if grabbed.read().is_some() {
            Dragging {
                cursor: "cursor-ew-resize",
                onmove: follow,
                onend: move |()| grabbed.set(None),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bar_is_never_gone_and_never_too_high() {
        assert_eq!(shape(&[0.0], 1.0), "M0.2 48.50h.6v3.00h-.6z");
        assert_eq!(shape(&[0.9], 2.0), "M0.2 0.00h.6v100.00h-.6z");
    }
}
