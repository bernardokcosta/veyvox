//! The list of files on their way, behind a button of the header.

use dioxus::prelude::*;

use super::{State, Transfer, Way, use_transfers};
use crate::{
    layers::{Align, At, Floating, Handle, Side},
    parts::HeaderButton,
    texts::use_texts,
};

const SHAPE: &str = "M12 4v12m0 0l-4-4m4 4l4-4M4 20h16";

/// Opens the list. Says how many are not there yet.
#[component]
pub(crate) fn TransfersButton() -> Element {
    let texts = use_texts();
    let transfers = use_transfers();
    let mut open = use_signal(|| None::<Handle>);
    let mut button = use_signal(|| None::<Handle>);
    // How many are under way, whether one failed, and whether there are none at all. The
    // button is not drawn again for how far they are.
    let about = use_memo(move || {
        let all = transfers.all();
        let is_open = |transfer: &&Transfer| {
            transfer.state.is_on_its_way() || transfer.state == State::Paused
        };
        let has_failed = all
            .iter()
            .any(|transfer| matches!(transfer.state, State::Failed(_)));
        (
            all.iter().filter(is_open).count(),
            has_failed,
            all.is_empty(),
        )
    });
    let (under_way, has_failed, is_idle) = about();
    rsx! {
        HeaderButton {
            shape: SHAPE,
            size: 20,
            is_drawn: true,
            is_faint: is_idle,
            name: texts.get("uploads:transfers.title"),
            is_open: open.read().is_some(),
            onmounted: move |handle| button.set(Some(handle)),
            onclick: move |()| {
                let next = button().filter(|_| open.peek().is_none());
                open.set(next);
            },
            if under_way > 0 {
                span {
                    class: "absolute -top-0.5 -right-0.5 text-on-accent text-[10px] font-medium rounded-full px-1.5 leading-4 min-w-[16px] text-center",
                    class: if has_failed { "bg-accent-rose" } else { "bg-accent-amber" },
                    {texts.number(under_way as u64)}
                }
            }
        }
        if let Some(at) = open() {
            List { at, onclose: move |()| open.set(None) }
        }
    }
}

#[component]
fn List(at: Handle, onclose: Callback<()>) -> Element {
    let texts = use_texts();
    let transfers = use_transfers();
    let all = transfers.all();
    rsx! {
        Floating {
            at: At::Element(at),
            side: Side::Below,
            align: Align::End,
            ondismiss: onclose,
            div { class: "w-[300px] glass rounded-lg overflow-hidden",
                div { class: "px-3 py-2 border-b border-border-soft text-xs flex justify-between items-center",
                    span { class: "text-txt-secondary",
                        {texts.count("uploads:transfers.count", all.len() as u64)}
                    }
                    button {
                        r#type: "button",
                        class: "text-txt-tertiary hover:text-txt-primary transition-colors touch-hit",
                        onclick: move |_| {
                            for transfer in transfers.all() {
                                if matches!(transfer.state, State::Done | State::Aborted) {
                                    transfers.remove(transfer.id);
                                }
                            }
                        },
                        {texts.get("uploads:transfers.clearCompleted")}
                    }
                }
                if all.is_empty() {
                    div { class: "px-3 py-6 text-center text-txt-tertiary text-xs",
                        {texts.get("uploads:transfers.empty")}
                    }
                }
                div { class: "max-h-[400px] overflow-y-auto",
                    for transfer in all {
                        Line { key: "{transfer.id:?}", transfer }
                    }
                }
            }
        }
    }
}

#[component]
fn Line(transfer: Transfer) -> Element {
    let texts = use_texts();
    let transfers = use_transfers();
    let Transfer {
        id,
        way,
        state,
        name,
        ..
    } = transfer.clone();
    let color = match state {
        State::Failed(_) => "bg-accent-rose",
        State::Done => "bg-accent-mint",
        _ => "bg-accent-mint/70",
    };
    let about = match &state {
        State::Done => texts.get("uploads:transfers.status.done"),
        State::Aborted => texts.get("uploads:transfers.status.aborted"),
        State::Failed(reason) => {
            let values: [(&str, &dyn std::fmt::Display); 1] =
                [("reason", &reason.text(way, texts))];
            texts.fill("uploads:transfers.status.failed", &values)
        }
        _ => {
            let values: [(&str, &dyn std::fmt::Display); 2] = [
                ("loaded", &texts.bytes(transfer.moved)),
                ("total", &texts.bytes(transfer.size)),
            ];
            texts.fill("uploads:transfers.status.progress", &values)
        }
    };
    let is_open = state.is_on_its_way() || state == State::Paused;
    let plain = "hover:text-txt-primary transition-colors";
    rsx! {
        div { class: "px-3 py-2 border-b border-border-soft last:border-none",
            div { class: "flex items-center gap-2 text-[11px]",
                span { class: "text-txt-tertiary text-[10px]",
                    if way == Way::ToServer { "↑" } else { "↓" }
                }
                span { class: "text-txt-primary truncate flex-1", {name} }
            }
            div { class: "mt-1 h-[3px] bg-surface-input rounded overflow-hidden",
                div { class: "h-full {color}", style: "width:{transfer.percent()}%" }
            }
            div { class: "mt-1 flex justify-between items-center text-[10px] text-txt-tertiary gap-2",
                span { class: "truncate", title: "{about}", {about.clone()} }
                span { class: "flex gap-2 flex-shrink-0",
                    if state == State::Active {
                        button { r#type: "button", class: plain, onclick: move |_| transfers.pause(id),
                            {texts.get("common:actions.pause")}
                        }
                    }
                    if state == State::Paused {
                        button { r#type: "button", class: plain, onclick: move |_| transfers.resume(id),
                            {texts.get("common:actions.resume")}
                        }
                    }
                    if is_open {
                        button {
                            r#type: "button",
                            class: "hover:text-accent-rose transition-colors",
                            onclick: move |_| transfers.abort(id),
                            {texts.get("common:actions.abort")}
                        }
                    }
                    if matches!(state, State::Failed(_)) {
                        button { r#type: "button", class: plain, onclick: move |_| transfers.resume(id),
                            {texts.get("common:actions.retry")}
                        }
                    }
                    if !is_open {
                        button { r#type: "button", class: plain, onclick: move |_| transfers.remove(id),
                            {texts.get("common:actions.dismiss")}
                        }
                    }
                }
            }
        }
    }
}
