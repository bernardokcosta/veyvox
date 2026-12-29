//! Buttons that somebody pressed outside of the window: on a notification.

use dioxus::prelude::*;
use veyvox_call::session::Session;
use veyvox_client::world::outbox::Outgoing;
use veyvox_domain::ids::ConversationId;

use crate::{
    calls::{Phone, use_phone},
    desk::Desk,
    host::now_ms,
    system::Press,
};

/// What nobody did yet. It waits until somebody is signed in.
#[derive(Clone, Copy)]
pub(crate) struct Pressed(pub(crate) Signal<Vec<Press>>);

/// Does what was pressed, for as long as somebody is signed in.
pub(crate) fn use_pressed() {
    let mut pressed = use_context::<Pressed>().0;
    let phone = use_phone();
    let desk: Desk = use_context();
    use_effect(move || {
        if pressed.read().is_empty() {
            return;
        }
        for press in pressed.take() {
            act(press, phone, desk);
        }
    });
}

fn act(press: Press, phone: Phone, desk: Desk) {
    match press {
        // It says how it shall be, not to change it: the notification may be older.
        Press::Mute(is_muted) => {
            if phone.session().peek().is_muted() != is_muted {
                phone.act(Session::toggle_mute);
            }
        }
        Press::Leave => phone.act(Session::leave),
        // Each answers its own call, or none.
        Press::Accept(id) => {
            if is_rung(desk, id) && phone.session().peek().can_answer(id) {
                phone.answer(id, false);
            }
        }
        Press::Decline(id) => {
            if is_rung(desk, id) {
                phone.act(|session, _| session.decline(id));
            }
        }
        Press::Reply(id, text) => desk.change(|world| {
            let kind = world.kind(id);
            let text = text.trim().to_owned();
            match kind.filter(|_| !text.is_empty()) {
                Some(kind) => world.send(Outgoing::new((kind, id), text, None, now_ms())),
                None => Vec::new(),
            }
        }),
        Press::Read(id, message) => desk.tell(|world| world.read_until(id, message)),
    }
}

fn is_rung(desk: Desk, id: ConversationId) -> bool {
    let known = desk.known.peek();
    let ring = known.as_ref().and_then(|world| world.calls().ringing());
    ring.is_some_and(|ring| ring.conversation_id == id)
}
