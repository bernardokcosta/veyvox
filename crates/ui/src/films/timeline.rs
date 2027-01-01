//! A line that is as long as what somebody chooses from it.

use std::rc::Rc;

use dioxus::prelude::*;

use crate::{
    layers::{Corner, Dragging},
    measure,
};

/// How far one key goes, as a share of the line.
const KEY_STEP: f64 = 0.05;

/// A thin line in the colour of Veyvox, which is thicker under the mouse and has a knob then.
#[component]
pub(super) fn Timeline(
    name: String,
    /// What it says to those who cannot see it.
    text: String,
    /// How far it is, from 0 to 1.
    part: f64,
    /// Up to where there is something to have.
    loaded: f64,
    /// What is at a part of it, to say that under the mouse.
    #[props(default)]
    hint: Option<Callback<f64, String>>,
    onchange: Callback<f64>,
) -> Element {
    let mut line = use_signal(|| None::<Rc<MountedData>>);
    // Where the line begins and how long it is, while the knob is dragged.
    let mut dragged = use_signal(|| None::<(f64, f64)>);
    // The part that is under the mouse.
    let mut pointed = use_signal(|| None::<f64>);
    let go = move |x: f64, place: (f64, f64)| {
        if let Some(part) = part_at(x, place) {
            onchange.call(part);
        }
    };
    let said = hint.zip(pointed()).map(|(hint, at)| (at, hint.call(at)));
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
            onmousemove: move |event| {
                let x = measure::point(&event).x;
                let line = line.peek().clone().filter(|_| hint.is_some());
                async move {
                    if let Some(line) = line
                        && let Ok(around) = measure::around(&line).await
                    {
                        pointed.set(part_at(x, (around.min_x(), around.width())));
                    }
                }
            },
            onmouseleave: move |_| pointed.set(None),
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
                class: "w-full rounded-full pointer-events-none transition-[height] duration-100",
                class: if dragged().is_some() { "h-1.5" } else { "h-1 group-hover/line:h-1.5 group-focus-visible/line:h-1.5" },
                style: "background:linear-gradient(to right, rgb(var(--accent-primary)) 0%, rgb(var(--accent-primary)) {percent}%, rgb(var(--tint) / 0.35) {percent}%, rgb(var(--tint) / 0.35) {loaded}%, rgb(var(--tint) / 0.15) {loaded}%, rgb(var(--tint) / 0.15) 100%)",
            }
            div {
                class: "absolute w-3 h-3 rounded-full bg-white shadow pointer-events-none transition-opacity",
                class: if dragged().is_some() { "opacity-100" } else { "opacity-0 group-hover/line:opacity-100 group-focus-visible/line:opacity-100" },
                style: "left:calc({percent}% - {part * 12.0}px)",
            }
            if let Some((at, text)) = said {
                div {
                    class: "absolute bottom-full mb-1.5 -translate-x-1/2 px-1.5 py-1 rounded-lg glass text-[11px] font-medium leading-none text-txt-primary whitespace-nowrap pointer-events-none",
                    // As far as it goes without leaving the line.
                    style: "left:clamp(18px, {at * 100.0}%, calc(100% - 18px));font-variant-numeric:tabular-nums",
                    {text}
                }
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

/// Which part of a line that begins at `left` a place on the page is.
fn part_at(x: f64, (left, length): (f64, f64)) -> Option<f64> {
    (length > 0.0).then(|| ((x - left) / length).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_beside_the_line_is_its_end() {
        let line = (100.0, 200.0);
        let parts = [50.0, 150.0, 400.0].map(|x| part_at(x, line));
        assert_eq!(parts, [Some(0.0), Some(0.25), Some(1.0)]);
        assert_eq!(part_at(50.0, (100.0, 0.0)), None);
    }
}
