use std::time::Duration;

use dioxus::prelude::*;
use veyvox_client::time::sleep;

use crate::{layout::use_layout, tasks::Keeper};

const SHOWN: Duration = Duration::from_secs(5);
/// The same with a button, which somebody has to reach first.
const OFFERED: Duration = Duration::from_secs(8);
/// Older ones make room.
const MOST: usize = 5;

/// What a short message is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Info,
    Warning,
    Success,
}

impl Tone {
    const fn border(self) -> &'static str {
        match self {
            Self::Info => "border-l-accent-sky",
            Self::Warning => "border-l-accent-amber",
            Self::Success => "border-l-accent-mint",
        }
    }
}

/// A button on a short message.
#[derive(Debug, Clone, PartialEq)]
struct Act {
    label: String,
    onclick: Callback<()>,
}

#[derive(Debug, Clone, PartialEq)]
struct Toast {
    id: u64,
    text: String,
    tone: Tone,
    act: Option<Act>,
}

#[derive(Default)]
struct Shown {
    toasts: Vec<Toast>,
    /// The number of the next one.
    next: u64,
}

/// Short messages in the corner, which go by themselves.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Toasts {
    shown: Signal<Shown>,
    /// How many pixels at the lower edge of a phone belong to something else.
    floor: Signal<u16>,
    keeper: Keeper,
}

impl Toasts {
    pub(crate) fn new() -> Self {
        Self {
            shown: Signal::default(),
            floor: Signal::new(0),
            keeper: Keeper::here(),
        }
    }

    pub(crate) fn show(self, tone: Tone, text: String) {
        let id = self.push(tone, text, None);
        self.keeper.spawn(async move {
            sleep(SHOWN).await;
            self.hide(id);
        });
    }

    /// Says something that goes by itself, with a button until then.
    pub(crate) fn offer(self, text: String, label: String, onclick: Callback<()>) {
        let id = self.push(Tone::Info, text, Some(Act { label, onclick }));
        self.keeper.spawn(async move {
            sleep(OFFERED).await;
            self.hide(id);
        });
    }

    /// Says something that stays until somebody clicks it, with a button. Whoever it belongs
    /// to has to [`hide`](Self::hide) it when they go.
    pub(crate) fn keep(
        self,
        tone: Tone,
        text: String,
        label: String,
        onclick: Callback<()>,
    ) -> u64 {
        self.push(tone, text, Some(Act { label, onclick }))
    }

    fn push(mut self, tone: Tone, text: String, act: Option<Act>) -> u64 {
        self.shown.with_mut(|shown| {
            if shown.toasts.len() == MOST {
                shown.toasts.remove(0);
            }
            let id = shown.next;
            shown.next += 1;
            shown.toasts.push(Toast {
                id,
                text,
                tone,
                act,
            });
            id
        })
    }

    /// Something did not work.
    pub(crate) fn warn(self, text: String) {
        self.show(Tone::Warning, text);
    }

    /// Leaves so many pixels free at the lower edge of a phone.
    pub(crate) fn stand_on(mut self, floor: u16) {
        if *self.floor.peek() != floor {
            self.floor.set(floor);
        }
    }

    pub(crate) fn hide(mut self, id: u64) {
        self.shown
            .with_mut(|shown| shown.toasts.retain(|toast| toast.id != id));
    }
}

/// Where to say something in short.
pub(crate) fn use_toasts() -> Toasts {
    use_context()
}

/// Where the short messages appear. Once, at the end of everything.
#[component]
pub(crate) fn ToastLayer() -> Element {
    let toasts = use_toasts();
    let shown = toasts.shown.read().toasts.clone();
    let is_pocket = use_layout().is_pocket();
    let place = if is_pocket {
        let floor = toasts.floor.read();
        format!(
            "left:12px;right:12px;bottom:calc({floor}px + 12px + var(--safe-bottom) + var(--keyboard))"
        )
    } else {
        "bottom:24px;right:24px".to_owned()
    };
    rsx! {
        div {
            class: "flex flex-col gap-2 pointer-events-none",
            class: if is_pocket { "items-center" },
            style: "position:fixed;z-index:300;{place}",
            role: "status",
            for toast in shown {
                div {
                    key: "{toast.id}",
                    class: "glass border-l-2 {toast.tone.border()} rounded-[10px] px-4 py-2.5 max-w-[320px] animate-slide-up pointer-events-auto cursor-pointer flex items-center gap-3",
                    onclick: move |_| toasts.hide(toast.id),
                    span { class: "flex-1 text-sm text-txt-primary leading-snug", {toast.text} }
                    if let Some(act) = toast.act {
                        button {
                            r#type: "button",
                            class: "shrink-0 px-2 py-1 touch:min-h-10 text-xs font-medium rounded-md text-accent-primary hover:bg-tint/[0.08] transition-colors",
                            onclick: move |event| {
                                event.stop_propagation();
                                act.onclick.call(());
                                toasts.hide(toast.id);
                            },
                            {act.label}
                        }
                    }
                }
            }
        }
    }
}
