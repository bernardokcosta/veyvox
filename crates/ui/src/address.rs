//! What is open, in the address bar of a browser: so that somebody can go back, load the page
//! again where they were, and give others an address.
//!
//! An app has no such bar, and nothing in here does anything there.

use std::rc::Rc;

use dioxus::prelude::*;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};

use crate::{
    account::Known,
    host::Host,
    place::{Place, settled, use_place},
    windows::{Window, use_windows},
};
use crate::{layout::use_layout, place::still_there};

/// What stands for the direct conversations instead of a space.
const HOME: &str = "@me";
/// What a code has as itself in an address. Codes that people choose may have any letters.
const PLAIN: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

/// What an address leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Named {
    SignIn,
    SignUp,
    Place(Place),
    /// The space of an invite with this code.
    Invitation(String),
}

impl Named {
    /// Reads the path of an address. One that leads nowhere is the home of whoever is signed
    /// in.
    fn read(path: &str) -> Self {
        let path = path.split(['?', '#']).next().unwrap_or_default();
        let mut parts = path.split('/').filter(|part| !part.is_empty());
        match (parts.next(), parts.next(), parts.next()) {
            (Some("login"), ..) => Self::SignIn,
            (Some("register"), ..) => Self::SignUp,
            (Some("join"), Some(code), None) => {
                let code = percent_decode_str(code).decode_utf8_lossy();
                Self::Invitation(code.into_owned())
            }
            (Some("channels"), Some(HOME), conversation) => {
                Self::Place(Place::Home(conversation.and_then(|it| it.parse().ok())))
            }
            (Some("channels"), Some(space), channel) => {
                Self::Place(space.parse().map_or(Place::Home(None), |space| {
                    Place::Space(space, channel.and_then(|it| it.parse().ok()))
                }))
            }
            _ => Self::Place(Place::Home(None)),
        }
    }

    fn path(&self) -> String {
        match self {
            Self::SignIn => "/login".to_owned(),
            Self::SignUp => "/register".to_owned(),
            Self::Invitation(code) => format!("/join/{}", utf8_percent_encode(code, PLAIN)),
            Self::Place(place) => {
                let space = place
                    .space()
                    .map_or(HOME.to_owned(), |space| space.to_string());
                match place.conversation() {
                    Some(id) => format!("/channels/{space}/{id}"),
                    None => format!("/channels/{space}"),
                }
            }
        }
    }
}

/// What somebody sees who is not signed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Gate {
    /// What the invite leads to that they came with.
    Invited,
    SignIn,
    SignUp,
}

impl Gate {
    const fn to(named: Option<&Named>) -> Self {
        match named {
            Some(Named::Invitation(_)) => Self::Invited,
            Some(Named::SignUp) => Self::SignUp,
            _ => Self::SignIn,
        }
    }
}

/// The address bar.
#[derive(Clone, Copy)]
pub(crate) struct Address {
    pub(crate) gate: Signal<Gate>,
    /// Where somebody wants to go, until they are there.
    wanted: Signal<Option<Named>>,
    /// What the bar says. `None` if there is none.
    shown: CopyValue<Option<Shown>>,
}

struct Shown {
    host: Rc<dyn Host>,
    now: Named,
    /// Somebody just came to it from outside. If that is not where they end up, nobody has to
    /// go back to it.
    is_new: bool,
}

impl Address {
    /// Reads what the page was opened with.
    pub(crate) fn new(host: &Rc<dyn Host>) -> Self {
        let named = host.address().map(|path| Named::read(&path));
        let shown = named.clone().map(|now| Shown {
            host: Rc::clone(host),
            now,
            is_new: true,
        });
        Self {
            gate: Signal::new(Gate::to(named.as_ref())),
            wanted: Signal::new(named),
            shown: CopyValue::new(shown),
        }
    }

    /// Somebody went back or forth in the browser.
    pub(crate) fn went(mut self, path: &str) {
        let named = Named::read(path);
        if let Some(shown) = &mut *self.shown.write() {
            shown.now = named.clone();
            shown.is_new = true;
        }
        self.gate.set(Gate::to(Some(&named)));
        self.wanted.set(Some(named));
    }

    /// The invite that somebody came with.
    pub(crate) fn invitation(self) -> Option<String> {
        match &*self.wanted.read() {
            Some(Named::Invitation(code)) => Some(code.clone()),
            _ => None,
        }
    }

    /// Where to begin.
    pub(crate) fn place(self) -> Place {
        match &*self.wanted.peek() {
            Some(Named::Place(place)) => *place,
            _ => Place::Home(None),
        }
    }

    /// Nobody is signed in any more, so nothing of the account stays in the bar. Only an
    /// invite is still to be used, maybe with another account.
    pub(crate) fn leave(mut self) {
        self.gate.set(Gate::SignIn);
        let shown = self.shown.peek();
        let Some(shown) = &*shown else {
            return;
        };
        self.wanted.set(Some(match &shown.now {
            Named::Invitation(code) => Named::Invitation(code.clone()),
            _ => Named::SignIn,
        }));
    }

    /// Shows where somebody is. If they came there step by step, they can go back.
    fn show(mut self, named: Named, is_stepwise: bool) {
        let mut shown = self.shown.write();
        let Some(shown) = &mut *shown else {
            return;
        };
        let is_new = std::mem::take(&mut shown.is_new);
        let path = named.path();
        if shown.now != named || is_new {
            // Whoever goes back from the first place is not to come to the entrance.
            let is_step =
                is_stepwise && !is_new && !matches!(shown.now, Named::SignIn | Named::SignUp);
            shown.host.show_address(&path, is_step);
            shown.now = named;
        }
    }
}

/// The address bar, if there is one.
pub(crate) fn use_address() -> Address {
    use_context()
}

/// Shows in the bar where somebody is who is signed in, and goes where it leads.
pub(crate) fn use_place_in_address() {
    let mut address = use_address();
    let known: Known = use_context();
    let mut place = use_place();
    let windows = use_windows();
    let layout = use_layout();
    // Somebody is somewhere only for a moment that is gone, or that has channels to show.
    let is_settled = use_memo(move || {
        let known = known.read();
        let here = place();
        known.as_ref().is_some_and(|world| {
            here == if layout.is_pocket() {
                still_there(world, here)
            } else {
                settled(world, here, |_| None)
            }
        })
    });
    use_effect(move || {
        let Some(wanted) = address.wanted.read().clone() else {
            return;
        };
        address.wanted.set(None);
        match wanted {
            Named::Invitation(code) => windows.open(Window::Invited(code)),
            Named::Place(there) => {
                windows.close();
                place.set(there);
            }
            // They are signed in already.
            Named::SignIn | Named::SignUp => {}
        }
    });
    use_effect(move || {
        let here = place();
        // Until the effect above went where the address leads, it is still right.
        let is_on_the_way = address.wanted.read().is_some();
        if address.shown.peek().is_none() || is_on_the_way || !is_settled() {
            return;
        }
        address.show(
            match windows.shown() {
                Some(Window::Invited(code)) => Named::Invitation(code),
                _ => Named::Place(here),
                // On a phone the screens are the steps, and going back closes them.
            },
            !layout.is_pocket(),
        );
    });
}

/// Shows in the bar what somebody sees who is not signed in.
pub(crate) fn use_gate_in_address() {
    let address = use_address();
    use_effect(move || {
        address.show(
            match ((address.gate)(), address.invitation()) {
                (Gate::Invited, Some(code)) => Named::Invitation(code),
                (Gate::SignUp, _) => Named::SignUp,
                _ => Named::SignIn,
            },
            true,
        );
    });
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn home(id: Option<u64>) -> Named {
        Named::Place(Place::Home(id.map(|id| id.to_string().parse().unwrap())))
    }

    fn space(channel: Option<&str>) -> Named {
        let channel = channel.map(|id| id.parse().unwrap());
        Named::Place(Place::Space("7".parse().unwrap(), channel))
    }

    #[rstest]
    #[case("/login", Named::SignIn)]
    #[case("/register", Named::SignUp)]
    #[case("/channels/@me", home(None))]
    #[case("/channels/@me/12", home(Some(12)))]
    #[case("/channels/7", space(None))]
    #[case("/channels/7/12", space(Some("12")))]
    #[case("/join/summer%20party", Named::Invitation("summer party".to_owned()))]
    fn an_address_leads_to_what_wrote_it(#[case] path: &str, #[case] named: Named) {
        assert_eq!(Named::read(path), named);
        assert_eq!(named.path(), path);
    }

    #[rstest]
    #[case("/")]
    #[case("/channels")]
    #[case("/channels/nothing")]
    #[case("/join")]
    #[case("/something/else")]
    fn an_address_that_leads_nowhere_is_home(#[case] path: &str) {
        assert_eq!(Named::read(path), home(None));
    }

    #[test]
    fn what_follows_the_path_changes_nothing() {
        assert_eq!(
            Named::read("/channels/7/12#notification"),
            space(Some("12"))
        );
        assert_eq!(Named::read("/login?redirect=/join/a"), Named::SignIn);
    }

    #[test]
    fn a_code_may_have_any_letters() {
        for code in ["olá/mundo", "100%", "a%2"] {
            let path = Named::Invitation(code.to_owned()).path();
            assert_eq!(Named::read(&path), Named::Invitation(code.to_owned()));
        }
    }
}
