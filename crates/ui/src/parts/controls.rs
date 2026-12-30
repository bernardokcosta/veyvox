//! What a form is made of besides text fields. The renderer has none of these itself.

use std::rc::Rc;

use dioxus::prelude::*;

use super::{
    Icon,
    shapes::{CHEVRON_DOWN, CLOSE},
};
use crate::{
    layers::{Align, At, Dragging, Floating, Handle, Side},
    measure,
    texts::use_texts,
};

/// The shape of a tick.
const CHECK: &str = "M9 16.17L4.83 12l-1.42 1.41L9 19 21 7l-1.41-1.41z";
/// How wide the handle of a slider is.
const THUMB: f64 = 12.0;
/// The width of a handle without a line.
pub(crate) const BARE_THUMB: f64 = 6.0;

/// A switch. It has no text of its own, so it needs a name.
#[component]
pub(crate) fn Toggle(
    is_on: bool,
    #[props(default)] is_off_limits: bool,
    name: String,
    onchange: Callback<bool>,
) -> Element {
    rsx! {
        button {
            r#type: "button",
            role: "switch",
            "aria-checked": "{is_on}",
            "aria-label": name,
            class: "relative inline-flex h-6 w-11 items-center rounded-full transition-colors flex-shrink-0",
            class: if is_on { "bg-accent-primary" } else { "bg-interactive-muted" },
            class: if is_off_limits { "cursor-not-allowed opacity-50" },
            disabled: is_off_limits,
            onclick: move |_| onchange.call(!is_on),
            span {
                class: "inline-block h-4 w-4 rounded-full bg-white transition-transform",
                class: if is_on { "translate-x-6" } else { "translate-x-1" },
            }
        }
    }
}

/// What a role or an exception says about a permission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Say {
    Allow,
    #[default]
    Nothing,
    Deny,
}

/// Three buttons, of which one is on.
#[component]
pub(crate) fn ThreeWay(
    value: Say,
    /// It shows its state, but nobody can change it.
    #[props(default)]
    is_locked: bool,
    name: String,
    onchange: Callback<Say>,
) -> Element {
    const BUTTON: &str = "w-6 h-6 flex items-center justify-center rounded-full transition-colors text-xs font-bold touch:h-9 touch:w-9";
    let texts = use_texts();
    let button = |own: Say, glyph: Element, key: &str| {
        let name = texts.get(key);
        let color = match (value == own, own) {
            (false, _) if is_locked => "text-txt-tertiary",
            (false, _) => "text-txt-tertiary hover:text-txt-secondary",
            (true, Say::Deny) => "bg-accent-rose/15 text-accent-rose",
            (true, Say::Nothing) => "bg-tint/[0.06] text-txt-tertiary",
            (true, Say::Allow) => "bg-accent-primary/15 text-accent-primary",
        };
        let cursor = if is_locked {
            "cursor-not-allowed"
        } else {
            "cursor-pointer"
        };
        // Pressing what is on already turns it off.
        let next = if value == own { Say::Nothing } else { own };
        rsx! {
            button {
                r#type: "button",
                class: "{BUTTON} {cursor} {color}",
                disabled: is_locked,
                "aria-pressed": "{value == own}",
                "aria-label": name.clone(),
                title: name,
                onclick: move |_| onchange.call(next),
                {glyph}
            }
        }
    };
    rsx! {
        div {
            role: "group",
            "aria-label": name,
            class: "flex items-center gap-0.5 bg-surface-input rounded-full p-0.5",
            class: if is_locked { "opacity-50" },
            {button(Say::Deny, rsx! { Icon { shape: CLOSE, size: 10 } }, "spaces:permissions.tristate.deny")}
            {button(Say::Nothing, rsx! { "/" }, "spaces:permissions.tristate.neutral")}
            {button(Say::Allow, rsx! { Icon { shape: CHECK, size: 12 } }, "spaces:permissions.tristate.allow")}
        }
    }
}

/// A box with a tick. What it is for stands next to it, in a `label` around both.
#[component]
pub(crate) fn Check(
    is_on: bool,
    #[props(default)] is_off_limits: bool,
    name: String,
    #[props(default = 16)] size: u32,
    onchange: Callback<bool>,
) -> Element {
    rsx! {
        button {
            r#type: "button",
            role: "checkbox",
            "aria-checked": "{is_on}",
            "aria-label": name,
            class: "rounded-[2.5px] border flex items-center justify-center transition-colors flex-shrink-0 disabled:opacity-50",
            class: if is_on { "bg-accent-primary border-accent-primary text-white" } else { "tick" },
            style: "width:{size}px;height:{size}px",
            disabled: is_off_limits,
            onclick: move |event| {
                event.stop_propagation();
                onchange.call(!is_on);
            },
            if is_on {
                Icon { shape: CHECK, size: size * 2 / 3 }
            }
        }
    }
}

/// Something is on its way.
#[component]
pub(crate) fn Spinner(
    #[props(default = 40)] size: u32,
    #[props(default)] class: String,
) -> Element {
    rsx! {
        div { class: "flex items-center justify-center {class}",
            svg {
                class: "animate-spin",
                width: "{size}",
                height: "{size}",
                view_box: "0 0 24 24",
                fill: "none",
                circle {
                    class: "opacity-25",
                    cx: "12",
                    cy: "12",
                    r: "10",
                    stroke: "currentColor",
                    stroke_width: "4",
                }
                path {
                    class: "opacity-75",
                    fill: "currentColor",
                    d: "M4 12a8 8 0 018-8V0C5.373 0 0 5.373 0 12h4zm2 5.291A7.962 7.962 0 014 12H0c0 3.042 1.135 5.824 3 7.938l3-2.647z",
                }
            }
        }
    }
}

/// The value at a part of the way, on a step.
fn value_at(part: f64, min: f64, max: f64, step: f64) -> f64 {
    let raw = min + part.clamp(0.0, 1.0) * (max - min);
    (min + ((raw - min) / step).round() * step).clamp(min, max)
}

/// Around a slider that has a line of its own: as high as a line of text, as in a browser.
pub(crate) const OWN_LINE: &str = "pt-1.5 pb-0.5";

/// A number on a line.
#[component]
pub(crate) fn Slider(
    value: f64,
    #[props(default)] min: f64,
    #[props(default = 100.0)] max: f64,
    #[props(default = 1.0)] step: f64,
    name: String,
    #[props(default)] is_off_limits: bool,
    #[props(default)] class: String,
    /// Only its handle is there, over something else that is drawn as the line.
    #[props(default)]
    is_bare: bool,
    /// While it moves.
    onchange: Callback<f64>,
    /// It was let go, at this value.
    #[props(default)]
    ondone: Option<Callback<f64>>,
) -> Element {
    let mut line = use_signal(|| None::<Rc<MountedData>>);
    // Where the line begins and how long it is, while the handle is dragged.
    let mut dragged = use_signal(|| None::<(f64, f64)>);
    let mut last = use_signal(|| value);
    let part = if max > min {
        ((value - min) / (max - min)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let percent = part * 100.0;
    let thumb = if is_bare { BARE_THUMB } else { THUMB };
    let mut go = move |x: f64, (left, length): (f64, f64)| {
        let next = value_at((x - left - thumb / 2.0) / (length - thumb), min, max, step);
        last.set(next);
        onchange.call(next);
    };
    let nudge = move |event: KeyboardEvent| {
        let steps = match event.key() {
            Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowDown) => -1.0,
            Key::Named(NamedKey::ArrowRight | NamedKey::ArrowUp) => 1.0,
            _ => return,
        };
        event.prevent_default();
        let next = (value + steps * step).clamp(min, max);
        onchange.call(next);
        if let Some(ondone) = ondone {
            ondone.call(next);
        }
    };
    rsx! {
        div {
            role: "slider",
            tabindex: if is_off_limits { "-1" } else { "0" },
            "aria-label": name,
            "aria-valuemin": "{min}",
            "aria-valuemax": "{max}",
            "aria-valuenow": "{value}",
            "data-drag": "",
            class: "w-full flex items-center outline-none {class}",
            class: if is_bare { "absolute inset-x-0 h-5" } else { "relative h-4" },
            class: if is_off_limits { "opacity-50 pointer-events-none" } else { "cursor-pointer" },
            onmounted: move |event| line.set(Some(event.data())),
            onmousedown: move |event| {
                event.stop_propagation();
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
            onkeydown: nudge,
            if !is_bare {
                div {
                    class: "w-full h-1.5 rounded-full",
                    style: "background:linear-gradient(to right, rgb(var(--accent-primary)) 0%, rgb(var(--accent-primary)) {percent}%, rgb(var(--interactive-muted)) {percent}%, rgb(var(--interactive-muted)) 100%)",
                }
            }
            div {
                class: "absolute bg-thumb shadow-md pointer-events-none",
                class: if is_bare { "w-1.5 h-5 rounded-sm" } else { "w-3 h-3 rounded-full" },
                style: "left:calc({percent}% - {part * thumb}px)",
            }
            if let Some(place) = dragged() {
                Dragging {
                    cursor: "cursor-pointer",
                    onmove: move |point: crate::layers::Corner| go(point.x, place),
                    onend: move |()| {
                        dragged.set(None);
                        if let Some(ondone) = ondone {
                            ondone.call(last());
                        }
                    },
                }
            }
        }
    }
}

/// One of the things that can be selected: what it is, and how it reads.
pub(crate) type Choice<T> = (T, String);

/// A field that opens a list to choose one thing from.
#[component]
pub(crate) fn Select<T: Clone + PartialEq + 'static>(
    value: T,
    choices: Vec<Choice<T>>,
    name: String,
    #[props(default)] is_off_limits: bool,
    #[props(default = "input-standard w-full".to_owned())] class: String,
    onchange: Callback<T>,
) -> Element {
    let mut anchor = use_signal(|| None::<Handle>);
    let mut width = use_signal(|| 0.0_f64);
    let mut is_open = use_signal(|| false);
    let current = choices.iter().position(|(choice, _)| *choice == value);
    let shown = current.map_or_default(|index| choices[index].1.clone());
    let values: Vec<T> = choices.iter().map(|(choice, _)| choice.clone()).collect();
    let keys = move |event: KeyboardEvent| {
        let next = match (event.key(), current) {
            (Key::Named(NamedKey::ArrowDown), Some(index)) => (index + 1).min(values.len() - 1),
            (Key::Named(NamedKey::ArrowUp), Some(index)) => index.saturating_sub(1),
            (Key::Named(NamedKey::ArrowDown | NamedKey::ArrowUp), None) => 0,
            _ => return,
        };
        event.prevent_default();
        if let Some(next) = values.get(next) {
            onchange.call(next.clone());
        }
    };
    rsx! {
        button {
            r#type: "button",
            role: "combobox",
            "aria-expanded": "{is_open}",
            "aria-label": name,
            class: "{class} flex items-center justify-between gap-2 text-left disabled:opacity-50",
            disabled: is_off_limits,
            onmounted: move |event| anchor.set(Some(Handle(event.data()))),
            onresize: move |event| {
                if let Ok(size) = event.get_border_box_size() {
                    width.set(size.width);
                }
            },
            // Else the press closes the list, and the click opens it again.
            onmousedown: move |event| {
                if is_open() {
                    event.stop_propagation();
                }
            },
            onclick: move |_| is_open.toggle(),
            onkeydown: keys,
            span { class: "truncate min-w-0", {shown} }
            Icon { shape: CHEVRON_DOWN, size: 20, class: "flex-shrink-0 text-txt-tertiary" }
        }
        if let (true, Some(anchor)) = (is_open(), anchor()) {
            Floating {
                at: At::Element(anchor),
                side: Side::Below,
                align: Align::Start,
                gap: 4.0,
                ondismiss: move |()| is_open.set(false),
                div {
                    role: "listbox",
                    class: "glass rounded-md py-1.5 max-h-[320px] overflow-y-auto scrollbar-thin",
                    style: "min-width:{width}px",
                    for (index , (choice , label)) in choices.into_iter().enumerate() {
                        button {
                            key: "{index}",
                            r#type: "button",
                            role: "option",
                            "aria-selected": "{current == Some(index)}",
                            class: "w-[calc(100%-12px)] mx-1.5 px-2 py-1.5 text-left text-sm rounded-sm flex items-center justify-between gap-2 hover:bg-accent-primary hover:text-white",
                            class: if current == Some(index) { "text-txt-primary" } else { "text-txt-secondary" },
                            onclick: move |_| {
                                is_open.set(false);
                                onchange.call(choice.clone());
                            },
                            span { {label} }
                            if current == Some(index) {
                                Icon { shape: CHECK, size: 14 }
                            }
                        }
                    }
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
    #[case(0.0, 0.0)]
    #[case(0.249, 50.0)]
    #[case(0.26, 50.0)]
    #[case(1.5, 200.0)]
    #[case(-1.0, 0.0)]
    fn a_slider_stops_at_steps_and_at_its_ends(#[case] part: f64, #[case] value: f64) {
        assert_eq!(value_at(part, 0.0, 200.0, 50.0), value);
    }
}
