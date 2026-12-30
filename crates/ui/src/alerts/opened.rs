//! What somebody opened from outside of the window: a notification, or a link.

use dioxus::prelude::*;
use veyvox_client::read_invite;

use crate::{
    account::{Known, use_api},
    parts::use_toasts,
    place::{Place, place_of, use_place},
    system::Goal,
    texts::use_texts,
    windows::{Window, use_windows, wrong_invite},
};

/// What is not on the screen yet. It waits until somebody is signed in.
#[derive(Clone, Copy)]
pub(crate) struct Opened(pub(crate) Signal<Option<Goal>>);

/// Goes to what was opened from outside, for as long as somebody is signed in.
pub(crate) fn use_opened() {
    let mut opened = use_context::<Opened>().0;
    let known: Known = use_context();
    let api = use_api();
    let mut place = use_place();
    let windows = use_windows();
    let toasts = use_toasts();
    let texts = use_texts();
    use_effect(move || {
        let Some(goal) = opened.read().clone() else {
            return;
        };
        opened.set(None);
        match goal {
            // The app does it before anybody has to be signed in.
            Goal::Update => {}
            Goal::Friends => place.set(Place::Home(None)),
            // One that is gone, or of another account, leads nowhere.
            Goal::Conversation(id) => {
                let there = known.peek().as_ref().and_then(|world| place_of(world, id));
                if let Some(there) = there {
                    place.set(there);
                }
            }
            Goal::Invitation(typed) => {
                let Some(api) = api.peek().clone() else {
                    return;
                };
                match read_invite(&typed, api.origin()) {
                    Ok(code) => windows.open(Window::Invitation(code)),
                    Err(reason) => toasts.warn(texts.get(wrong_invite(reason))),
                }
            }
        }
    });
}
