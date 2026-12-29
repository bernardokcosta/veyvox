//! Whether the app starts together with the computer.

use crate::identity::Identity;

/// What a start with the computer adds, so that no window opens.
pub const HIDDEN: &str = "--hidden";

/// What the system has written down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Entry {
    /// Whether it starts with the computer.
    pub is_on: bool,
    /// Whether it then opens no window. Not every system writes that down, and none does
    /// while it is off.
    pub is_hidden: Option<bool>,
}

/// The system did not take it.
#[derive(Debug, thiserror::Error)]
#[error("the system does not change what starts with it: {0}")]
pub struct AutostartError(pub(crate) String);

impl AutostartError {
    pub(crate) fn new(error: impl std::fmt::Display) -> Self {
        Self(error.to_string())
    }
}

/// The place where the system keeps what starts with it.
pub struct Autostart(crate::system::autostart::Entries);

impl Autostart {
    /// `None` where the app cannot start itself, such as in a sandbox.
    #[must_use]
    pub fn new(identity: &Identity) -> Option<Self> {
        crate::system::autostart::Entries::new(identity).map(Self)
    }

    /// What is written down. People also change it in the settings of the system.
    #[must_use]
    pub fn read(&self) -> Entry {
        self.0.read()
    }

    /// Turns it on or off.
    ///
    /// # Errors
    ///
    /// [`AutostartError`] if the system does not take it.
    pub fn write(&self, is_on: bool, is_hidden: bool) -> Result<(), AutostartError> {
        self.0.write(is_on, is_hidden)
    }

    /// Corrects an entry that an older version left, or that leads to where the app is not
    /// any more. One that somebody turned off stays off.
    pub fn renew(&self) {
        self.0.renew();
    }
}
