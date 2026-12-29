//! Keys that do something whatever window is in front.
//!
//! They are only listened to: the program in front gets every key as well. Nothing is
//! listened to while nobody chose any keys, and nothing but the chosen ones ever leaves
//! this module.
//!
//! On Wayland no program may listen. There the desktop asks people itself, see
//! [`portal`].

mod matcher;
mod places;
#[cfg(target_os = "linux")]
pub mod portal;

use std::sync::Arc;

use parking_lot::Mutex;

pub(crate) use self::places::meant;
pub use self::{
    matcher::{Combination, Input, Matcher, Press},
    places::{PLACES, Place, named},
};
use crate::system::keys::Listener;

/// Why keys cannot be listened to.
#[derive(Debug, thiserror::Error)]
pub enum KeysError {
    /// Only whoever uses the computer can allow it, in the settings of the system.
    #[error("nobody allowed the app to listen to keys")]
    NotAllowed,
    /// The system refused.
    #[error("the system does not tell about keys: {0}")]
    Failed(String),
}

/// What gets the inputs. The systems call it from a thread of their own.
pub(crate) type Sink = Arc<dyn Fn(Input) + Send + Sync>;

/// Listens to the keys that somebody chose.
///
/// The matcher stays locked while something is told, so that an end never comes before its
/// beginning.
pub struct Keys<A> {
    matcher: Arc<Mutex<Matcher<A>>>,
    tell: Arc<dyn Fn(Press<A>) + Send + Sync>,
    listener: Option<Listener>,
}

impl<A: Copy + Eq + Send + 'static> Keys<A> {
    /// Listens to nothing yet. `tell` is called from another thread and must not wait.
    pub fn new(tell: impl Fn(Press<A>) + Send + Sync + 'static) -> Self {
        Self {
            matcher: Arc::default(),
            tell: Arc::new(tell),
            listener: None,
        }
    }

    /// Listens to these keys from now on. What went on and has no keys any more ends.
    ///
    /// # Errors
    ///
    /// [`KeysError`] if the system does not let it. Then nothing is listened to.
    pub fn follow(&mut self, wanted: Vec<(A, Combination)>) -> Result<(), KeysError> {
        let has_keys = !wanted.is_empty();
        let has_mouse = wanted.iter().any(|(_, it)| it.button.is_some());
        self.with(|matcher| matcher.follow(wanted));
        if !has_keys {
            self.stop();
            return Ok(());
        }

        let is_enough = |it: &Listener| it.has_mouse() || !has_mouse;
        if self.listener.as_ref().is_some_and(is_enough) {
            return Ok(());
        }
        self.stop();
        self.listener = Some(Listener::start(self.sink(), has_mouse)?);
        Ok(())
    }

    /// Whether the system tells about keys now.
    #[must_use]
    pub const fn is_listening(&self) -> bool {
        self.listener.is_some()
    }

    fn stop(&mut self) {
        self.listener = None;
        self.with(|matcher| matcher.handle(Input::Lost));
    }

    fn sink(&self) -> Sink {
        let (matcher, tell) = (Arc::clone(&self.matcher), Arc::clone(&self.tell));
        Arc::new(move |input| {
            let mut matcher = matcher.lock();
            for press in matcher.handle(input) {
                tell(press);
            }
        })
    }

    fn with(&self, change: impl FnOnce(&mut Matcher<A>) -> Vec<Press<A>>) {
        let mut matcher = self.matcher.lock();
        for press in change(&mut matcher) {
            (self.tell)(press);
        }
    }
}

impl<A> Drop for Keys<A> {
    fn drop(&mut self) {
        self.listener = None;
        let matcher = std::mem::take(&mut *self.matcher.lock());
        for action in matcher.into_active() {
            (self.tell)(Press {
                action,
                is_down: false,
            });
        }
    }
}

/// Whether the person using the computer let the app listen. Asks them if `asks`.
#[must_use]
pub fn is_allowed(asks: bool) -> bool {
    crate::system::keys::is_allowed(asks)
}
