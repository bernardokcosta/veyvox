//! What only admins of the instance do.

pub mod accounts;
pub mod invites;

use veyvox_domain::ids::UserId;
use veyvox_protocol::ErrorCode;

use crate::{App, Result};

impl App {
    /// Whether this account may administer the instance.
    ///
    /// # Errors
    ///
    /// Refuses with `forbidden` if it may not.
    pub fn require_admin(&self, user_id: UserId) -> Result<()> {
        if self.facts.is_admin(user_id) {
            Ok(())
        } else {
            Err(ErrorCode::Forbidden.into())
        }
    }
}
