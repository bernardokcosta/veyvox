use std::{rc::Rc, time::Duration};

use dioxus::{core::Task, prelude::*};
use veyvox_client::time::sleep;

use crate::{layout::use_layout, measure};

const DELAY: Duration = Duration::from_millis(300);
const DISTANCE: f64 = 12.0;

/// The one name of something that is shown next to it. Drawn above everything else, where
/// nothing cuts it off.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Tip {
    text: String,
    left: f64,
    /// Of its middle.
    top: f64,
}

/// Names what is under the mouse, to its right. A finger rests on nothing.
#[component]
pub(crate) fn Tooltip(
    text: String,
    /// Something else names it at the moment.
    #[props(default)]
    is_off: bool,
    children: Element,
) -> Element {
    let layout = use_layout();
    let mut shown: Signal<Option<Tip>> = use_context();
    let mut anchor = use_signal(|| None::<Rc<MountedData>>);
    let mut waiting = use_signal(|| None::<Task>);
    let mut hide = move || {
        if let Some(task) = waiting.take() {
            task.cancel();
        }
        if shown.peek().is_some() {
            shown.set(None);
        }
    };
    use_drop(hide);
    use_effect(use_reactive!(|is_off| {
        if is_off {
            hide();
        }
    }));

    let show = move |_| {
        if is_off || layout.is_touched() || layout.is_pocket() {
            return;
        }
        let text = text.clone();
        let task = spawn(async move {
            sleep(DELAY).await;
            let Some(anchor) = anchor.peek().clone() else {
                return;
            };
            if let Ok(around) = measure::around(&anchor).await {
                shown.set(Some(Tip {
                    text,
                    left: around.max_x() + DISTANCE,
                    top: around.center().y,
                }));
            }
        });
        waiting.set(Some(task));
    };
    rsx! {
        div {
            class: "relative inline-flex",
            onmounted: move |event| anchor.set(Some(event.data())),
            onmouseenter: show,
            onmouseleave: move |_| hide(),
            {children}
        }
    }
}

/// Where the name appears. Once, at the end of everything.
#[component]
pub(crate) fn TooltipLayer() -> Element {
    let shown: Signal<Option<Tip>> = use_context();
    let tip = shown.read();
    let Some(tip) = tip.as_ref() else {
        return rsx! {};
    };
    rsx! {
        div {
            role: "tooltip",
            class: "fixed z-[300] px-3 py-1.5 text-sm font-medium text-txt-primary glass rounded-md whitespace-nowrap pointer-events-none",
            style: "left:{tip.left}px;top:{tip.top}px;transform:translateY(-50%)",
            "{tip.text}"
        }
    }
}
