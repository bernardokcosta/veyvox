//! What goes wrong here and not between client and server, told to whoever runs the server.

use std::rc::Rc;

use dioxus::prelude::*;
use veyvox_call::session::{Connection, Trouble as CallTrouble};
use veyvox_client::{
    api::Api,
    reports::{CRASHED_AT, Trouble, next_logged},
};

use crate::{
    account::Known,
    calls::Phone,
    host::use_host,
    settings::{self, use_settings},
};

/// Tells about calls that fail, errors in the log, and a crash of this app the last time.
/// Only as far as whoever is signed in wants that.
pub(crate) fn use_troubles(phone: &Phone, api: ReadSignal<Api>, known: Known) {
    let phone = *phone;
    let host = use_host();
    let settings = use_settings();
    // Before the effects of the first drawing, so that the choice of last time is heard first.
    use_hook(|| settings.peek().server(api.peek().clone()));
    let chosen = use_memo(move || {
        let world = known.read();
        Some(world.as_ref()?.me().own?.error_reports)
    });
    let choice_host = Rc::clone(&host);
    use_effect(move || {
        let Some(is_wanted) = chosen() else {
            return;
        };
        let api = api.peek().clone();
        let mut next = settings.peek().clone();
        if next.tell_of_trouble(api.origin(), is_wanted) {
            settings::change(&*choice_host, settings, |settings| *settings = next);
        }
        api.reports().choose(is_wanted);
    });
    use_effect(move || {
        let kept = host.load(CRASHED_AT).unwrap_or_default();
        if let Ok(Some(place)) = serde_json::from_str::<Option<String>>(&kept) {
            host.save(CRASHED_AT, "null".to_owned());
            api.read().reports().tell(Trouble::Crash(place));
        }
    });
    use_future(move || async move {
        loop {
            let trouble = next_logged().await;
            api.peek().reports().tell(trouble);
        }
    });

    let trouble = use_memo(move || {
        let session = phone.session();
        let session = session.read();
        of_call(session.connection(), session.trouble())
    });
    use_effect(move || {
        if let Some(trouble) = trouble() {
            api.peek().reports().tell(trouble);
        }
    });
}

/// What is to be told about a call that does so.
fn of_call(connection: Connection, trouble: Option<CallTrouble>) -> Option<Trouble> {
    match (trouble, connection) {
        (Some(_), _) => Some(Trouble::CallFailed),
        (None, Connection::Reconnecting) => Some(Trouble::CallReconnecting),
        (None, _) => None,
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case(Connection::Connected, None, None)]
    #[case(Connection::Reconnecting, None, Some(Trouble::CallReconnecting))]
    #[case(Connection::None, Some(CallTrouble::Lost), Some(Trouble::CallFailed))]
    fn only_a_call_that_does_not_work_is_told(
        #[case] connection: Connection,
        #[case] trouble: Option<CallTrouble>,
        #[case] told: Option<Trouble>,
    ) {
        assert_eq!(of_call(connection, trouble), told);
    }
}
