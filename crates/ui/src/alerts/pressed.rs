//! Buttons that somebody pressed outside of the window: on a notification.

use dioxus::prelude::*;
use veyvox_call::session::Session;
use veyvox_client::world::World;
use veyvox_domain::ids::ConversationId;

use crate::{
    calls::{Phone, use_phone},
    desk::Desk,
    host::now_ms,
    system::Press,
};

/// How long somebody who took a call waits until the app is back in touch with the server. A
/// phone stops the connection of an app that nobody sees.
const PATIENCE_MS: i64 = 20_000;

/// What nobody did yet. It waits until somebody is signed in.
#[derive(Clone, Copy)]
pub(crate) struct Pressed(pub(crate) Signal<Vec<Press>>);

/// Does what was pressed, for as long as somebody is signed in.
pub(crate) fn use_pressed() {
    let mut pressed = use_context::<Pressed>().0;
    let phone = use_phone();
    let desk: Desk = use_context();
    let mut taken = use_signal(|| None::<Taken>);
    use_effect(move || {
        if pressed.read().is_empty() {
            return;
        }
        for press in pressed.take() {
            match press {
                Press::Accept(id) => taken.set(Some(Taken {
                    id,
                    until_ms: now_ms() + PATIENCE_MS,
                })),
                press => act(press, &phone, desk),
            }
        }
    });
    use_effect(move || {
        let Some(call) = *taken.read() else {
            return;
        };
        let known = desk.known.read();
        // Others of a group may have taken it before, and then nothing rings any more.
        let goes_on = known
            .as_ref()
            .is_some_and(|world| rings(world, call.id) || world.calls().room(call.id).is_some());
        drop(known);
        let can_answer = phone.session().read().can_answer(call.id);
        let Some(shall_answer) = call.decide(goes_on && can_answer, now_ms()) else {
            return;
        };
        taken.set(None);
        let is_there = phone.session().peek().room().map(|room| room.id) == Some(call.id);
        if shall_answer && !is_there {
            phone.answer(call.id, false);
        }
    });
}

/// A call that somebody took on a notification.
#[derive(Clone, Copy)]
struct Taken {
    id: ConversationId,
    until_ms: i64,
}

impl Taken {
    /// Whether to go into it now. `None` is to wait: it may be known in a moment.
    const fn decide(self, is_possible: bool, now_ms: i64) -> Option<bool> {
        if now_ms > self.until_ms {
            Some(false)
        } else if is_possible {
            Some(true)
        } else {
            None
        }
    }
}

fn act(press: Press, phone: &Phone, desk: Desk) {
    match press {
        // It says how it shall be, not to change it: the notification may be older.
        Press::Mute(is_muted) => {
            if phone.session().peek().is_muted() != is_muted {
                phone.act(Session::toggle_mute);
            }
        }
        Press::Leave => phone.act(Session::leave),
        // See [`Taken`].
        Press::Accept(_) => {}
        // Each answers its own call, or none.
        Press::Decline(id) => {
            let known = desk.known.peek();
            if known.as_ref().is_some_and(|world| rings(world, id)) {
                phone.act(|session, _| session.decline(id));
            }
        }
        Press::Reply(id, message, text) => {
            desk.change(|world| world.answer(id, message, &text, now_ms()));
        }
        Press::Read(id, message) => desk.tell(|world| world.read_until(id, message)),
    }
}

fn rings(world: &World, id: ConversationId) -> bool {
    let ring = world.calls().ringing();
    ring.is_some_and(|ring| ring.conversation_id == id)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::it_rings(true, 1000, Some(true))]
    #[case::the_app_is_not_back_yet(false, 1000, None)]
    #[case::nobody_waits_any_more(false, 1001, Some(false))]
    #[case::another_call_much_later(true, 1001, Some(false))]
    fn a_call_is_taken_once_it_is_known(
        #[case] is_possible: bool,
        #[case] now_ms: i64,
        #[case] expected: Option<bool>,
    ) {
        let taken = Taken {
            id: ConversationId::new(1),
            until_ms: 1000,
        };
        assert_eq!(taken.decide(is_possible, now_ms), expected);
    }
}
