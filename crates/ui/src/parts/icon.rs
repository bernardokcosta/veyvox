use dioxus::prelude::*;

const BOX: u32 = 24;

/// A shape in the colour of the text around it.
#[component]
pub(crate) fn Icon(
    shape: &'static str,
    #[props(default = BOX)] size: u32,
    /// The width of the box the shape was drawn in.
    #[props(default = BOX)]
    of: u32,
    #[props(default)] class: String,
) -> Element {
    rsx! {
        svg {
            class,
            width: "{size}",
            height: "{size}",
            view_box: "0 0 {of} {of}",
            fill: "currentColor",
            "aria-hidden": "true",
            path { d: shape }
        }
    }
}

/// A shape made of lines, in the colour of the text around it.
#[component]
pub(crate) fn Drawn(
    shape: &'static str,
    #[props(default = BOX)] size: u32,
    /// How wide its lines are.
    #[props(default = 2.0)]
    line: f32,
    #[props(default)] class: String,
) -> Element {
    rsx! {
        svg {
            class,
            width: "{size}",
            height: "{size}",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "{line}",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            "aria-hidden": "true",
            path { d: shape }
        }
    }
}

/// An icon for something that can be off, and then is crossed out.
#[component]
pub(crate) fn Crossed(
    shapes: Vec<&'static str>,
    #[props(default = true)] is_off: bool,
    #[props(default = 20)] size: u32,
) -> Element {
    rsx! {
        svg {
            width: "{size}",
            height: "{size}",
            view_box: "0 0 24 24",
            fill: "currentColor",
            "aria-hidden": "true",
            for shape in shapes {
                path { key: "{shape}", d: shape }
            }
            if is_off {
                line {
                    x1: "3",
                    y1: "3",
                    x2: "21",
                    y2: "21",
                    stroke: "currentColor",
                    stroke_width: "2.5",
                    stroke_linecap: "round",
                }
            }
        }
    }
}

/// A speaker that says nothing.
#[component]
pub(crate) fn Silent(#[props(default = 20)] size: u32) -> Element {
    rsx! {
        svg {
            width: "{size}",
            height: "{size}",
            view_box: "0 0 24 24",
            fill: "currentColor",
            stroke: "currentColor",
            stroke_linecap: "round",
            "aria-hidden": "true",
            path { d: "M3 9v6h4l5 5V4L7 9H3z", stroke_width: "0" }
            line { x1: "17", y1: "7", x2: "23", y2: "13", stroke_width: "2.5" }
            line { x1: "23", y1: "7", x2: "17", y2: "13", stroke_width: "2.5" }
        }
    }
}
