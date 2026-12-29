//! The account that is signed in, for everything that shows some of it.

use dioxus::prelude::*;
use veyvox_client::{api::Api, world::World};

/// How to ask the server something as this account.
pub(crate) type Account = Signal<Option<Api>>;

/// Everything known, `None` until the server said it.
pub(crate) type Known = Signal<Option<World>>;

/// The server, for what needs no answer from the world.
pub(crate) fn use_api() -> Account {
    use_context()
}

/// The part of the world that a component shows, `None` until there is a world. The
/// component is drawn again only when that part changes, however much else happens.
///
/// `view` has to read what can change from signals. The identity of a row does not change:
/// rows have a key.
pub(crate) fn use_view<T: Clone + PartialEq + 'static>(
    mut view: impl FnMut(&World) -> T + 'static,
) -> Option<T> {
    let known: Known = use_context();
    use_memo(move || known.read().as_ref().map(&mut view)).cloned()
}

/// Whether there is a connection to the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Line {
    /// Not yet, or not any more.
    #[default]
    Down,
    Up,
    /// Never: the server and this version are too far apart in age.
    TooDifferent,
}
