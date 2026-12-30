//! What the server writes into a conversation about the conversation itself.

use veyvox_domain::ids::{ConversationId, UserId};
use veyvox_protocol::{ServerEvent, SystemEvent};
use veyvox_store::Write;

use crate::{App, Failure, Result, hub::Audience};

/// As it is stored.
///
/// # Errors
///
/// Fails if it cannot be written as JSON.
pub(crate) fn content(event: &SystemEvent) -> Result<String> {
    serde_json::to_string(event).map_err(|error| Failure::Broken(error.to_string()))
}

impl App {
    /// Writes a system message in the name of `author` and shows it to `readers`.
    pub(super) fn note(
        &self,
        write: &mut Write<'_>,
        id: ConversationId,
        author: UserId,
        event: &SystemEvent,
        readers: &[UserId],
    ) -> Result<()> {
        let message = self.write_system_message(write, id, author, content(event)?)?;
        self.announce(
            write,
            Audience::Users(readers.to_vec()),
            ServerEvent::DmMessageCreated { message },
        );
        Ok(())
    }
}
