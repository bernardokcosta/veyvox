use dioxus::prelude::*;

use super::{Drawn, Icon};
use crate::layers::{Handle, use_layers};

/// A button in the header of what is open. What is on top of it goes inside.
#[component]
pub(crate) fn HeaderButton(
    shape: &'static str,
    #[props(default = 24)] size: u32,
    name: String,
    /// For a button that opens something, or turns something on.
    #[props(default)]
    is_open: bool,
    #[props(default)] is_off: bool,
    /// The shape is a line, not an area.
    #[props(default)]
    is_drawn: bool,
    /// There is nothing behind it at the moment.
    #[props(default)]
    is_faint: bool,
    #[props(default)] onmounted: Option<Callback<Handle>>,
    onclick: Callback<()>,
    #[props(default = VNode::empty())] children: Element,
) -> Element {
    let layers = use_layers();
    let mut own = use_signal(|| None::<Handle>);
    rsx! {
        button {
            r#type: "button",
            title: "{name}",
            "aria-label": "{name}",
            "aria-expanded": "{is_open}",
            disabled: is_off,
            class: "relative w-8 h-8 flex-shrink-0 flex items-center justify-center transition-colors rounded-[6px] disabled:opacity-50 disabled:cursor-not-allowed touch:w-10 touch:h-10",
            class: if is_open {
                "text-txt-primary bg-interactive-active"
            } else if is_faint {
                "text-txt-faint hover:text-txt-tertiary hover:bg-interactive-hover"
            } else {
                "text-txt-secondary desktop:text-txt-tertiary hover:text-txt-primary hover:bg-interactive-hover"
            },
            onmounted: move |event| {
                own.set(Some(Handle(event.data())));
                if let Some(onmounted) = onmounted {
                    onmounted.call(Handle(event.data()));
                }
            },
            // What it opened would go with the press, and come back with the click.
            onmousedown: move |event| {
                event.stop_propagation();
                layers.press_opener(own.peek().as_ref());
            },
            onclick: move |_| onclick.call(()),
            if is_drawn {
                Drawn { shape, size }
            } else {
                Icon { shape, size }
            }
            {children}
        }
    }
}
