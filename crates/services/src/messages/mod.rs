//! Messages, in channels and direct conversations alike.

pub mod channel;
pub mod draft;
pub mod history;
pub mod search;
pub(crate) mod stored;
pub mod system;
pub mod unread;
pub mod view;

/// The longest text of a message, counted as JavaScript does.
pub const MAX_LENGTH: usize = veyvox_protocol::MAX_MESSAGE_LENGTH;
