//! What happened to a conversation, told between its messages.

use dioxus::prelude::*;
use veyvox_client::world::history::Shared;
use veyvox_domain::ids::MessageId;
use veyvox_locale::{DateStyle, Formats, Piece};
use veyvox_protocol::{CallStatus, SystemEvent};

use super::{Jump, people::author, space_invite::SpaceInvite};
use crate::{
    account::use_view,
    clock::use_seconds,
    parts::{Icon, shapes},
    texts::use_texts,
    wording::event_sentence,
};

/// One line, or a card for a call.
#[component]
pub(super) fn System(message: Shared) -> Element {
    let texts = use_texts();
    let content = message.content.clone().unwrap_or_default();
    let event = serde_json::from_str::<SystemEvent>(&content).ok();
    let named = use_view(move |world| author(world, &message));
    let Some(actor) = named.map(|named| named.name) else {
        return rsx! {};
    };
    match event {
        Some(SystemEvent::CallHistory {
            started_at,
            connected_at,
            ended_at,
            status,
        }) => rsx! {
            Call { actor, started_at, connected_at, ended_at, status }
        },
        Some(SystemEvent::MessagePinned { message_id }) => rsx! {
            Pinned { actor, id: message_id }
        },
        Some(SystemEvent::SpaceInvite {
            space_id,
            invite_code,
            snapshot,
            ..
        }) => rsx! {
            SpaceInvite {
                sender: actor,
                space: space_id,
                code: invite_code,
                snapshot,
            }
        },
        event => {
            let symbol = event.as_ref().and_then(symbol);
            rsx! {
                div { class: "flex items-center justify-center py-1 px-4 select-none",
                    span { class: "flex items-center gap-1.5 text-xs text-txt-tertiary",
                        if let Some(symbol) = symbol {
                            span { {symbol} }
                        }
                        {event_sentence(event.as_ref(), &actor, texts)}
                    }
                }
            }
        }
    }
}

/// Only symbols that the emoji font has: the others are not on every computer.
const fn symbol(event: &SystemEvent) -> Option<&'static str> {
    match event {
        SystemEvent::CallHistory { .. } => Some("☎️"),
        SystemEvent::MemberAdded { .. } => Some("→"),
        SystemEvent::MemberRemoved { .. } => Some("←"),
        SystemEvent::OwnerChanged { .. } => Some("👑"),
        SystemEvent::NameChanged { .. } => Some("✏️"),
        SystemEvent::IconChanged => Some("🖼️"),
        SystemEvent::MessagePinned { .. }
        | SystemEvent::SpaceInvite { .. }
        | SystemEvent::ChannelPoke { .. } => None,
    }
}

#[component]
fn Pinned(actor: String, id: MessageId) -> Element {
    let texts = use_texts();
    let jump = use_context::<Jump>();
    let pieces = texts.pieces("chat:pins.system", &[("actor", &actor)]);
    rsx! {
        div { class: "flex items-center justify-center gap-1.5 py-1 px-4 select-none",
            Icon { shape: shapes::PIN, size: 14, class: "text-txt-tertiary flex-shrink-0" }
            span { class: "text-xs text-txt-tertiary min-w-0 break-words",
                for piece in pieces {
                    match piece {
                        Piece::Text(text) => rsx! {
                            {text}
                        },
                        Piece::Break => rsx! {},
                        Piece::Tagged(_, text) => rsx! {
                            button {
                                r#type: "button",
                                class: "text-txt-secondary font-medium hover:underline hover:text-txt-primary",
                                onclick: move |_| jump.to(id),
                                {text}
                            }
                        },
                    }
                }
            }
        }
    }
}

struct Look {
    frame: &'static str,
    text: &'static str,
    badge: &'static str,
    mark: &'static str,
}

const fn look(status: CallStatus) -> Look {
    match status {
        CallStatus::Active => Look {
            frame: "border-accent-mint/25 bg-accent-mint/[0.04]",
            text: "text-accent-mint",
            badge: "bg-accent-mint/10",
            mark: "M7 12h2l2-5 2 10 2-5h2",
        },
        CallStatus::Ended => Look {
            frame: "border-accent-sky/20 bg-accent-sky/[0.04]",
            text: "text-accent-sky",
            badge: "bg-accent-sky/10",
            mark: "m7 12 3 3 7-7",
        },
        CallStatus::Ringing => Look {
            frame: "border-accent-amber/25 bg-accent-amber/[0.04]",
            text: "text-accent-amber",
            badge: "bg-accent-amber/10",
            mark: "M12 8v4l3 2",
        },
        CallStatus::Cancelled => Look {
            frame: "border-txt-secondary/20 bg-txt-secondary/[0.04]",
            text: "text-txt-secondary",
            badge: "bg-txt-secondary/10",
            mark: "m8 8 8 8m0-8-8 8",
        },
        CallStatus::Missed => Look {
            frame: "border-accent-rose/25 bg-accent-rose/[0.04]",
            text: "text-accent-rose",
            badge: "bg-accent-rose/10",
            mark: "M16 8 8 16m0-7v7h7",
        },
        CallStatus::Rejected => Look {
            frame: "border-accent-rose/25 bg-accent-rose/[0.04]",
            text: "text-accent-rose",
            badge: "bg-accent-rose/10",
            mark: "m7 17 10-10",
        },
        CallStatus::Interrupted => Look {
            frame: "border-accent-coral/25 bg-accent-coral/[0.04]",
            text: "text-accent-coral",
            badge: "bg-accent-coral/10",
            mark: "M12 7v6m0 3v1",
        },
    }
}

/// How long a call took in seconds, or takes by now. A call the server lost has no length.
fn length(status: CallStatus, from: Option<i64>, to: Option<i64>, now_ms: i64) -> Option<u64> {
    let from = from.filter(|_| status != CallStatus::Interrupted)?;
    let taken = to.unwrap_or(now_ms) - from;
    Some(u64::try_from(taken / 1000).unwrap_or_default())
}

#[component]
fn Call(
    actor: String,
    started_at: i64,
    #[props(!optional)] connected_at: Option<i64>,
    #[props(!optional)] ended_at: Option<i64>,
    status: CallStatus,
) -> Element {
    let texts = use_texts();
    let look = look(status);
    let is_active = status == CallStatus::Active;
    // Only a call that goes on follows the clock.
    let now_ms = use_seconds(is_active);
    let length = length(status, connected_at, ended_at, now_ms);
    let pulse = if is_active {
        "motion-safe:animate-pulse"
    } else {
        ""
    };
    rsx! {
        div { class: "px-4 py-2",
            div { class: "max-w-lg overflow-hidden rounded-2xl border {look.frame}",
                div { class: "flex items-start gap-3 px-4 pt-4 pb-3",
                    div {
                        "aria-hidden": "true",
                        class: "shrink-0 flex h-10 w-10 items-center justify-center rounded-xl {look.badge} {look.text}",
                        svg {
                            width: "22",
                            height: "22",
                            view_box: "0 0 24 24",
                            fill: "none",
                            stroke: "currentColor",
                            stroke_width: "1.7",
                            stroke_linecap: "round",
                            stroke_linejoin: "round",
                            circle { cx: "12", cy: "12", r: "9", opacity: "0.4" }
                            path { d: look.mark }
                        }
                    }
                    div { class: "min-w-0 flex-1",
                        div { class: "inline-flex items-center gap-1.5 rounded-full px-2 py-0.5 text-ui-micro font-semibold {look.badge} {look.text}",
                            span {
                                "aria-hidden": "true",
                                class: "h-1.5 w-1.5 shrink-0 rounded-full bg-current {pulse}",
                            }
                            {texts.get(&format!("voice:history.status.{}", status.as_str()))}
                        }
                        div { class: "mt-1.5 text-xs leading-relaxed text-txt-secondary break-words",
                            {texts.fill("voice:history.startedBy", &[("actor", &actor)])}
                        }
                    }
                    if let Some(length) = length {
                        div { class: "shrink-0 text-right",
                            div { class: "text-xl font-semibold leading-none tracking-tight tabular-nums {look.text}",
                                {Formats::duration(length)}
                            }
                            div { class: "mt-1 text-ui-micro text-txt-tertiary", {texts.get("voice:history.duration")} }
                        }
                    }
                }
                div { class: "grid grid-cols-2 gap-x-4 gap-y-3 border-t border-border-soft bg-well/10 px-4 py-3",
                    Moment { label: "voice:history.from", at: connected_at.unwrap_or(started_at) }
                    if let Some(at) = ended_at {
                        Moment { label: "voice:history.to", at }
                    }
                }
            }
        }
    }
}

#[component]
fn Moment(label: &'static str, at: i64) -> Element {
    let texts = use_texts();
    rsx! {
        div { class: "min-w-0",
            div { class: "text-ui-micro uppercase tracking-wider text-txt-tertiary mb-1", {texts.get(label)} }
            div { class: "flex flex-wrap items-baseline gap-x-2 gap-y-0.5",
                span { class: "text-xs font-medium tabular-nums text-txt-secondary", {texts.date(at, DateStyle::Time)} }
                span { class: "text-ui-micro text-txt-tertiary", {texts.date(at, DateStyle::Medium)} }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_is_as_long_as_it_was_connected() {
        assert_eq!(
            length(CallStatus::Ended, Some(1000), Some(61_500), 0),
            Some(60)
        );
        assert_eq!(length(CallStatus::Active, Some(1000), None, 3000), Some(2));
        assert_eq!(length(CallStatus::Missed, None, Some(1000), 0), None);
        assert_eq!(length(CallStatus::Interrupted, Some(1), Some(2), 0), None);
    }
}
