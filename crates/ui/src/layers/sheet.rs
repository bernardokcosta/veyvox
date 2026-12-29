//! What comes up from the lower edge of a phone.

use std::time::Duration;

use dioxus::prelude::*;
use veyvox_client::time::{Instant, sleep};

use super::{Above, Kind, pull::Pull, use_layers};
use crate::measure;

/// How long it takes to go.
const GOING: Duration = Duration::from_millis(200);

/// How high it gets, and who moves what does not fit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Room {
    /// Almost everything, and it moves its content itself.
    #[default]
    Most,
    /// A bit more than half, for a content that has its own lists.
    Half,
}

impl Room {
    const fn height(self) -> &'static str {
        match self {
            Self::Most => "100% - 48px - var(--keyboard)",
            Self::Half => "60% - var(--keyboard) * 0.6",
        }
    }

    const fn shade(self) -> &'static str {
        match self {
            Self::Most => "bg-black/50",
            Self::Half => "bg-black/30",
        }
    }

    const fn content(self) -> &'static str {
        match self {
            Self::Most => "overflow-y-auto",
            Self::Half => "overflow-hidden flex flex-col",
        }
    }
}

/// Something at the lower edge, over everything else. Goes away with a tap beside it, and
/// when its upper part is pulled down.
#[component]
pub(crate) fn Sheet(
    /// What it is called for whoever cannot see it.
    #[props(default, into)]
    name: Option<String>,
    #[props(default = "glass-bubble")] class: &'static str,
    #[props(default)] room: Room,
    /// Stands above the content and can be pulled as well.
    #[props(default = VNode::empty())]
    top: Element,
    onclose: Callback<()>,
    /// What going back does instead of closing it.
    #[props(default)]
    onback: Option<Callback<()>>,
    children: Element,
) -> Element {
    let layers = use_layers();
    let mut pull = use_signal(|| None::<Pull>);
    let mut is_going = use_signal(|| false);
    // It came up already, and must not do it again when it is let go.
    let mut was_pulled = use_signal(|| false);
    let release = move |_| {
        let Some(last) = pull.take() else {
            return;
        };
        if last.closes() {
            is_going.set(true);
            spawn(async move {
                sleep(GOING).await;
                onclose.call(());
            });
        }
    };
    let offset = if is_going() {
        layers.size().height
    } else {
        pull().map_or(0.0, |pull| pull.offset())
    };
    let transition = if pull.read().is_some() {
        "none"
    } else {
        "transform 200ms cubic-bezier(0.22,1,0.36,1)"
    };
    let motion = if was_pulled() {
        format!("transform:translateY({offset}px);transition:{transition};")
    } else {
        String::new()
    };
    rsx! {
        Above { kind: Kind::Dialog, ondismiss: onback.unwrap_or(onclose),
            div {
                class: "fixed inset-0 z-[300] {room.shade()}",
                onclick: move |_| onclose.call(()),
            }
            div {
                role: "dialog",
                "aria-modal": "true",
                "aria-label": name,
                class: "fixed left-0 right-0 z-[301] rounded-t-2xl flex flex-col {class}",
                class: if was_pulled() { "" } else { "animate-slide-up-sheet" },
                style: "bottom:var(--keyboard);max-height:calc({room.height()});padding-bottom:var(--safe-bottom);{motion}",
                div {
                    class: "flex-shrink-0 touch-none",
                    ontouchstart: move |event| {
                        if let [finger] = &event.touches()[..] {
                            was_pulled.set(true);
                            pull.set(Some(Pull::begin(measure::finger(finger).y, Instant::now())));
                        }
                    },
                    ontouchmove: move |event| {
                        if let (Some(finger), Some(pull)) = (event.touches().first(), &mut *pull.write()) {
                            pull.follow(measure::finger(finger).y, Instant::now());
                        }
                    },
                    ontouchend: release,
                    ontouchcancel: move |_| pull.set(None),
                    div {
                        "aria-hidden": "true",
                        class: "w-10 h-1 bg-txt-tertiary/30 rounded-full mx-auto mt-2 mb-1",
                    }
                    {top}
                }
                div { class: "flex-1 min-h-0 {room.content()}", {children} }
            }
        }
    }
}
