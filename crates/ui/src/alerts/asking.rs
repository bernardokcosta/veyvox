//! Asks once whether the phone may show notifications: after somebody signed in, and never
//! during a call. What the phone asks is the only question. Later it is in the settings.

use std::rc::Rc;

use dioxus::prelude::*;
use veyvox_call::session::Session;

use crate::{
    calls::use_call,
    host::use_host,
    push::use_notifying,
    system::{Allowed, Permit},
};

/// Whoever closes the question without an answer is not asked again either.
const ASKED: &str = "notices-asked";

pub(crate) fn use_question_about_notices() {
    let host = use_host();
    let mut notices = use_notifying().notices;
    let is_calling = use_call(|session: &Session| session.is_busy());
    use_effect(use_reactive!(|is_calling| {
        let is_open = host
            .permits()
            .is_some_and(|permits| permits.notices == Allowed::NotAsked);
        if is_calling || !is_open || host.load(ASKED).is_some() {
            return;
        }
        host.save(ASKED, "1".to_owned());
        let host = Rc::clone(&host);
        spawn(async move {
            host.allow(Permit::Notices).await;
            notices.set(host.notices());
        });
    }));
}
