//! A channel or conversation, as a screen.

use dioxus::prelude::*;
use veyvox_call::session::Session;
use veyvox_domain::ids::ConversationId;

use super::{Step, header::BackButton, shapes, use_pocket};
use crate::{
    account::use_view,
    calls::{use_call, use_phone},
    frame::{
        direct::{begin, use_call_of},
        main::{EmptyCall, Open, PHONE},
    },
    parts::{Drawn, Icon},
    place::Place,
    talk::{Conversation, Pins},
    texts::use_texts,
    transfers::TransfersButton,
};

#[component]
pub(super) fn TalkScreen(place: Place) -> Element {
    let texts = use_texts();
    let pocket = use_pocket();
    let open = use_view(move |world| Open::of(world, place.conversation()?, texts)).flatten();
    let placeholder =
        |name: &str| texts.fill("chat:composer.placeholder.channel", &[("name", &name)]);
    let (id, title, placeholder, members, is_call_possible) = match open {
        // Its conversation is on the way.
        None => {
            return rsx! {
                super::Header { title: "" }
            };
        }
        Some(Open::Voice { id, name }) => {
            return rsx! {
                super::Header { title: name.clone() }
                EmptyCall { id, name }
            };
        }
        Some(Open::Text {
            id, space, name, ..
        }) => (
            id,
            format!("# {name}"),
            placeholder(&name),
            Some(Step::Members(space)),
            false,
        ),
        Some(Open::Conversation {
            id,
            name,
            target,
            is_group,
            is_deserted,
            ..
        }) => (
            id,
            name,
            texts.fill("spaces:main.dm.composerPlaceholder", &[("target", &target)]),
            is_group.then_some(Step::Group(id)),
            !is_deserted,
        ),
    };
    let label = match members {
        Some(Step::Group(_)) => "dm:groupInfo.title",
        _ => "common:labels.members",
    };
    rsx! {
        div { class: "flex flex-col h-full bg-surface-chat",
            Conversation { place: id, placeholder,
                header { class: "h-12 flex items-center gap-2 px-3 border-b border-border-soft bg-surface-base flex-shrink-0",
                    BackButton {}
                    h1 { class: "flex-1 min-w-0 text-sm font-semibold text-txt-primary truncate", {title} }
                    TransfersButton {}
                    Pins {}
                    if is_call_possible {
                        CallButton { id }
                    }
                    if let Some(members) = members {
                        button {
                            r#type: "button",
                            class: "w-8 h-8 touch:w-10 touch:h-10 flex-shrink-0 flex items-center justify-center text-txt-secondary hover:text-txt-primary",
                            "aria-label": texts.get(label),
                            onclick: move |_| pocket.open(members),
                            Drawn { shape: shapes::PEOPLE, size: 20, line: 1.5 }
                        }
                    }
                }
            }
        }
    }
}

/// What the button for a call does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Calls {
    /// This is where the call is: it is shown.
    Here,
    /// It rings at the others, and stops.
    Rings,
    /// Others are in a call already.
    Running,
    Possible,
    /// Another call goes on.
    Busy,
}

/// Calls the others, or goes to the call that there is.
#[component]
fn CallButton(id: ConversationId) -> Element {
    let texts = use_texts();
    let pocket = use_pocket();
    let phone = use_phone();
    let call = use_call_of(id);
    let (is_here, rings) = use_call(move |session| {
        (
            session.room().is_some_and(|room| room.id == id),
            session.ringing().is_some_and(|ring| ring.id == id),
        )
    });
    let state = if is_here {
        Calls::Here
    } else if rings {
        Calls::Rings
    } else if !call.can_begin {
        Calls::Busy
    } else if call.is_running {
        Calls::Running
    } else {
        Calls::Possible
    };
    let (label, colors) = match state {
        Calls::Here => (
            "mobile:chat.openCall",
            "bg-accent-mint/20 text-accent-mint group-hover:bg-accent-mint/30",
        ),
        Calls::Rings => (
            "mobile:chat.cancelCall",
            "bg-accent-rose/20 text-accent-rose group-hover:bg-accent-rose/30",
        ),
        Calls::Running => (
            "spaces:main.dm.joinCall",
            "text-accent-mint group-hover:text-accent-mint/80",
        ),
        Calls::Possible => (
            "spaces:main.dm.startVoiceCall",
            "text-txt-secondary group-hover:text-txt-primary",
        ),
        Calls::Busy => ("spaces:main.dm.startVoiceCall", "text-txt-faint"),
    };
    rsx! {
        button {
            r#type: "button",
            class: "group w-11 h-11 -mx-1.5 flex-shrink-0 flex items-center justify-center rounded-full disabled:cursor-not-allowed",
            disabled: state == Calls::Busy,
            "aria-label": texts.get(label),
            onclick: move |_| match state {
                Calls::Here => pocket.open(Step::Call),
                Calls::Rings => phone.act(|session: &mut Session, _| session.stop_calling()),
                Calls::Running | Calls::Possible => {
                    begin(&phone, id, state == Calls::Running, false);
                }
                Calls::Busy => {}
            },
            span { class: "w-8 h-8 rounded-full flex items-center justify-center transition-colors {colors} touch:h-10 touch:w-10",
                Icon {
                    shape: PHONE,
                    size: 20,
                    class: if state == Calls::Rings { "rotate-[135deg]" } else { "" },
                }
            }
        }
    }
}
