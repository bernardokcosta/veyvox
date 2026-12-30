//! What goes wrong here and not between client and server, told to whoever runs the server.

use dioxus::prelude::*;
use veyvox_call::session::{Connection, Trouble as CallTrouble};
use veyvox_client::reports::{CRASHED_AT, Trouble};

use crate::{account::Account, calls::Phone, host::use_host};

/// Tells about calls that fail, and about a crash of this app the last time.
pub(crate) fn use_troubles(phone: &Phone, account: Account) {
    let phone = *phone;
    let host = use_host();
    use_effect(move || {
        let Some(api) = &*account.read() else {
            return;
        };
        let kept = host.load(CRASHED_AT).unwrap_or_default();
        if let Ok(Some(place)) = serde_json::from_str::<Option<String>>(&kept) {
            host.save(CRASHED_AT, "null".to_owned());
            api.reports().tell(Trouble::Crash(place));
        }
    });

    let trouble = use_memo(move || {
        let session = phone.session();
        let session = session.read();
        of_call(session.connection(), session.trouble())
    });
    use_effect(move || {
        if let (Some(trouble), Some(api)) = (trouble(), &*account.peek()) {
            api.reports().tell(trouble);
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
