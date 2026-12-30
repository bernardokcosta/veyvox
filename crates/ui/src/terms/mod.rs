//! What people agree to before they use a server: the terms of Veyvox and those of the
//! server.

mod documents;
mod gate;

use dioxus::prelude::*;
use veyvox_client::{
    Origin,
    api::{Api, Failure},
};
use veyvox_protocol::{ErrorCode, Terms, TermsState, VEYVOX_TERMS};

pub(crate) use self::{documents::Documents, gate::TermsGate};
use crate::settings::Settings;

/// What there is to agree to on a server.
pub(crate) const fn needed(server_revision: u32) -> Terms {
    Terms {
        veyvox: VEYVOX_TERMS,
        server: server_revision,
    }
}

/// What this device agreed to there at some time, whoever sat at it.
pub(crate) fn kept(settings: &Settings, origin: &Origin) -> Terms {
    settings
        .accepted_terms
        .get(&origin.to_string())
        .copied()
        .unwrap_or_default()
}

/// What was agreed to since the app started and belongs to no account yet: whoever signs in
/// next agreed to it.
#[derive(Clone, Copy)]
pub(crate) struct Agreement(Signal<Option<(Origin, Terms)>>);

impl Agreement {
    pub(crate) fn new() -> Self {
        Self(Signal::new(None))
    }

    pub(crate) fn with(self, origin: &Origin) -> Terms {
        match &*self.0.read() {
            Some((there, terms)) if there == origin => *terms,
            _ => Terms::default(),
        }
    }

    pub(crate) fn set(mut self, origin: &Origin, terms: Terms) {
        self.0.set(Some((origin.clone(), terms)));
    }

    pub(crate) fn forget(mut self) {
        self.0.set(None);
    }
}

pub(crate) fn use_agreement() -> Agreement {
    use_context()
}

/// What happens to somebody whom the server just let in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Admission {
    /// Nothing is left to agree to.
    Free,
    /// They agreed before they signed in. The account does not know it yet.
    Owed(Terms),
    /// They have to agree first, to these.
    Asked(Terms),
}

/// `state` is what the server says about the account: nothing if it is from before there
/// were any terms. Then what this device `kept` counts.
pub(crate) const fn admission(state: Option<TermsState>, agreed: Terms, kept: Terms) -> Admission {
    let Some(state) = state else {
        let needed = needed(0);
        return if agreed.cover(needed) || kept.cover(needed) {
            Admission::Free
        } else {
            Admission::Asked(needed)
        };
    };
    let needed = needed(state.server_revision);
    if state.accepted.cover(needed) {
        Admission::Free
    } else if agreed.cover(needed) {
        Admission::Owed(agreed)
    } else {
        Admission::Asked(needed)
    }
}

/// Whether the server refused something because its terms are others by now.
pub(crate) fn has_other_terms(failure: &Failure) -> bool {
    matches!(failure, Failure::Refused(refusal) if refusal.code == Some(ErrorCode::TermsChanged))
}

/// The address of a server, as people write it.
pub(crate) fn server_name(api: &Api) -> String {
    api.origin().at("/").authority().to_owned()
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const NONE: Terms = Terms {
        veyvox: 0,
        server: 0,
    };

    const fn state(accepted: Terms, server_revision: u32) -> TermsState {
        TermsState {
            accepted,
            server_revision,
        }
    }

    #[rstest]
    #[case::accepted_before(Some(state(needed(2), 2)), NONE, NONE, Admission::Free)]
    #[case::just_agreed(Some(state(NONE, 2)), needed(2), NONE, Admission::Owed(needed(2)))]
    #[case::never_asked(Some(state(NONE, 0)), NONE, NONE, Admission::Asked(needed(0)))]
    #[case::the_server_has_others(
        Some(state(needed(1), 2)),
        NONE,
        NONE,
        Admission::Asked(needed(2))
    )]
    #[case::somebody_else_at_this_device(
        Some(state(NONE, 0)),
        NONE,
        needed(0),
        Admission::Asked(needed(0))
    )]
    #[case::older_server(None, NONE, needed(0), Admission::Free)]
    #[case::older_server_for_the_first_time(None, NONE, NONE, Admission::Asked(needed(0)))]
    fn somebody_is_let_in_once_they_agreed(
        #[case] state: Option<TermsState>,
        #[case] agreed: Terms,
        #[case] kept: Terms,
        #[case] expected: Admission,
    ) {
        assert_eq!(admission(state, agreed, kept), expected);
    }
}
