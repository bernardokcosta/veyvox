//! What a direct conversation says about its call, and what begins one.

use dioxus::prelude::*;
use veyvox_call::session::Session;
use veyvox_client::world::World;
use veyvox_domain::ids::{ConversationId, UserId};

use super::main::PHONE;
use crate::{
    account::use_view,
    calls::{Phone, use_call, use_phone},
    clock::use_seconds,
    parts::{Icon, shapes},
    people::People,
    texts::use_texts,
};

const SECOND: i64 = 1000;
const MINUTE: i64 = 60;

/// What there is to know about the call of a conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Call {
    /// Somebody is in it.
    pub(crate) is_running: bool,
    /// Until when it waits for the other, if somebody is alone in it.
    waits_until: Option<i64>,
    pub(crate) can_begin: bool,
}

pub(crate) fn use_call_of(id: ConversationId) -> Call {
    let (is_running, waits_until, is_rung) = use_view(move |world| {
        let calls = world.calls();
        let room = calls.room(id);
        (
            room.is_some_and(|room| !room.people.is_empty()),
            calls.waits_until(id),
            calls.ringing().is_some(),
        )
    })
    .unwrap_or_default();
    let is_rung = use_memo(use_reactive!(|is_rung| is_rung));
    let can_begin = use_call(move |session| session.can_call(id, is_rung()));
    Call {
        is_running,
        waits_until,
        can_begin,
    }
}

/// Goes into the call that there is, or calls the others.
pub(crate) fn begin(phone: &Phone, id: ConversationId, is_running: bool, with_camera: bool) {
    if is_running {
        phone.answer(id, with_camera);
    } else {
        phone.call(id, with_camera);
    }
}

/// Opens the conversation with somebody, and calls them if that is possible now.
pub(super) fn call_somebody(people: &People, phone: &Phone, user: UserId, with_camera: bool) {
    let (people, phone) = (*people, *phone);
    people.write_to(user, move || {
        let Some(id) = people.place.peek().conversation() else {
            return;
        };
        let known = people.desk.known.peek();
        let calls = known.as_ref().map(World::calls);
        let is_running = calls
            .and_then(|calls| calls.room(id))
            .is_some_and(|room| !room.people.is_empty());
        let is_rung = calls.is_some_and(|calls| calls.ringing().is_some());
        drop(known);
        if phone.can_call(id, is_rung) {
            begin(&phone, id, is_running, with_camera);
        }
    });
}

/// A call with sound, and one with pictures.
#[component]
pub(super) fn CallButtons(id: ConversationId) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let call = use_call_of(id);
    let color = if call.is_running {
        "text-accent-mint hover:text-accent-mint/80"
    } else {
        "text-txt-tertiary hover:text-txt-primary"
    };
    let buttons = [
        (PHONE, "spaces:main.dm.startVoiceCall", false),
        (shapes::CAMERA, "spaces:main.dm.startVideoCall", true),
    ];
    rsx! {
        for (shape , title , with_camera) in buttons {
            button {
                key: "{title}",
                r#type: "button",
                disabled: !call.can_begin,
                class: "w-8 h-8 flex items-center justify-center transition-colors rounded-[6px] hover:bg-interactive-hover disabled:opacity-50 disabled:cursor-not-allowed {color} touch:h-10 touch:w-10",
                title: texts.get(if call.is_running { "spaces:main.dm.joinCall" } else { title }),
                onclick: move |_| {
                    if call.can_begin {
                        begin(&phone, id, call.is_running, with_camera);
                    }
                },
                Icon { shape }
            }
        }
    }
}

/// It rings at the others.
#[component]
pub(crate) fn Calling(id: ConversationId, name: String) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let rings = use_call(move |session| session.ringing().is_some_and(|ring| ring.id == id));
    rsx! {
        if rings {
            div { class: "bg-status-online/10 border-b border-status-online/20 px-4 py-3 flex items-center justify-between flex-shrink-0",
                div { class: "flex items-center gap-2 min-w-0",
                    Icon { shape: PHONE, size: 20, class: "text-status-online animate-pulse flex-shrink-0" }
                    span { class: "text-status-online text-sm font-medium truncate",
                        {texts.fill("spaces:main.dm.calling", &[("name", &name)])}
                    }
                }
                button {
                    r#type: "button",
                    class: "px-3 py-1 bg-accent-rose hover:bg-accent-rose/80 text-white text-xs font-medium rounded transition-colors touch:min-h-10",
                    onclick: move |_| phone.act(|session: &mut Session, _| session.stop_calling()),
                    {texts.get("common:actions.cancel")}
                }
            }
        }
    }
}

/// "1:05" until then.
fn remaining(until_ms: i64, now_ms: i64) -> String {
    // A second that has begun counts.
    let seconds = ((until_ms - now_ms).max(0) + SECOND - 1) / SECOND;
    format!("{}:{:02}", seconds / MINUTE, seconds % MINUTE)
}

/// Others are in a call here, or one of them waits in it for the other.
#[component]
pub(crate) fn CallStatus(id: ConversationId) -> Element {
    let texts = use_texts();
    let phone = use_phone();
    let call = use_call_of(id);
    let now = use_seconds(call.waits_until.is_some());
    let says = call.waits_until.map_or_else(
        || texts.get("voice:callOngoing"),
        |until| {
            texts.fill(
                "voice:callWaiting",
                &[("remaining", &remaining(until, now))],
            )
        },
    );
    rsx! {
        if call.is_running {
            div {
                role: "status",
                class: "shrink-0 flex items-center justify-between gap-3 px-4 py-2 bg-accent-mint/10 border-b border-accent-mint/20 text-xs text-txt-primary",
                span { {says} }
                button {
                    r#type: "button",
                    class: "rounded-md px-3 py-1 bg-accent-mint/20 disabled:opacity-50 touch:min-h-10",
                    disabled: !call.can_begin,
                    onclick: move |_| {
                        if call.can_begin {
                            begin(&phone, id, true, false);
                        }
                    },
                    {texts.get("voice:rejoinCall")}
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
    #[case(65_000, "1:05")]
    #[case(64_001, "1:05")]
    #[case(9_000, "0:09")]
    #[case(-5_000, "0:00")]
    fn it_counts_down_to_nothing(#[case] left_ms: i64, #[case] expected: &str) {
        assert_eq!(remaining(1_000_000 + left_ms, 1_000_000), expected);
    }
}
