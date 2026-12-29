//! A line that is as long as what somebody chooses from it.

use std::rc::Rc;

use dioxus::prelude::*;

use crate::{
    layers::{Corner, Dragging},
    measure,
};

/// How far one key goes, as a share of the line.
const KEY_STEP: f64 = 0.05;

/// A thin line with a knob that is there only under the mouse.
#[component]
pub(super) fn Timeline(
    name: String,
    /// What it says to those who cannot see it.
    text: String,
    /// How far it is, from 0 to 1.
    part: f64,
    /// Up to where there is something to have.
    loaded: f64,
    onchange: Callback<f64>,
) -> Element {
    let mut line = use_signal(|| None::<Rc<MountedData>>);
    // Where the line begins and how long it is, while the knob is dragged.
    let mut dragged = use_signal(|| None::<(f64, f64)>);
    let go = move |x: f64, (left, length): (f64, f64)| {
        if length > 0.0 {
            onchange.call(((x - left) / length).clamp(0.0, 1.0));
        }
    };
    let (percent, loaded) = (part * 100.0, loaded.max(part) * 100.0);
    rsx! {
        div {
            role: "slider",
            tabindex: "0",
            "aria-label": name,
            "aria-valuemin": "0",
            "aria-valuemax": "100",
            "aria-valuenow": "{percent.round()}",
            "aria-valuetext": text,
            "data-drag": "",
            class: "group/line relative w-full h-4 flex items-center cursor-pointer outline-none",
            onmounted: move |event| line.set(Some(event.data())),
            onclick: move |event| event.stop_propagation(),
            ondoubleclick: move |event| event.stop_propagation(),
            onmousedown: move |event| {
                let x = measure::point(&event).x;
                let line = line.peek().clone();
                async move {
                    let Some(line) = line else {
                        return;
                    };
                    if let Ok(around) = measure::around(&line).await {
                        let place = (around.min_x(), around.width());
                        dragged.set(Some(place));
                        go(x, place);
                    }
                }
            },
            onkeydown: move |event| {
                let next = match event.key() {
                    Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowDown) => part - KEY_STEP,
                    Key::Named(NamedKey::ArrowRight | NamedKey::ArrowUp) => part + KEY_STEP,
                    Key::Named(NamedKey::Home) => 0.0,
                    Key::Named(NamedKey::End) => 1.0,
                    _ => return,
                };
                event.prevent_default();
                event.stop_propagation();
                onchange.call(next.clamp(0.0, 1.0));
            },
            div {
                class: "w-full h-1 rounded-full pointer-events-none",
                style: "background:linear-gradient(to right, rgb(var(--film)) 0%, rgb(var(--film)) {percent}%, rgba(var(--film),0.6) {percent}%, rgba(var(--film),0.6) {loaded}%, rgba(var(--film),0.3) {loaded}%, rgba(var(--film),0.3) 100%)",
            }
            div {
                class: "absolute w-3 h-3 rounded-full bg-current pointer-events-none",
                class: if dragged().is_some() { "opacity-100" } else { "opacity-0 group-hover/line:opacity-100 group-focus/line:opacity-100" },
                style: "left:calc({percent}% - {part * 12.0}px)",
            }
            if let Some(place) = dragged() {
                Dragging {
                    cursor: "cursor-pointer",
                    onmove: move |point: Corner| go(point.x, place),
                    onend: move |()| dragged.set(None),
                }
            }
        }
    }
}
