//! Bots: accounts that programs use, what their owners do with them, and the commands
//! people give them.
//!
//! A bot belongs to a person, who alone may change it. Anybody who manages a space may
//! add any bot to it.

pub mod commands;
mod profile;
mod spaces;
mod tokens;

use veyvox_domain::ids::UserId;
use veyvox_protocol::ErrorCode;
use veyvox_store::rusqlite::Connection;

pub use self::{
    profile::{Bot, BotActivity, ChangeBot, FoundBot, NewBot},
    spaces::{AddBot, BotSpace},
    tokens::{BotToken, BotTokens, NewBotToken},
};
use crate::{App, Result, limits::Limit};

/// The time in which most of the limits here count, in seconds.
const QUARTER_HOUR: f64 = 15.0 * 60.0;

/// How often people may change something about bots.
pub(crate) struct BotLimits {
    creations: Limit<UserId>,
    changes: Limit<UserId>,
    memberships: Limit<UserId>,
    searches: Limit<UserId>,
    /// Tokens somebody makes for bots they have.
    tokens: Limit<UserId>,
    /// Times somebody replaces every token of a bot.
    resets: Limit<UserId>,
    /// Times somebody looks at tokens or ends one.
    token_changes: Limit<UserId>,
    /// Times a bot replaces its commands.
    registrations: Limit<UserId>,
    /// Commands somebody gives.
    invocations: Limit<UserId>,
}

impl Default for BotLimits {
    fn default() -> Self {
        let per_quarter_hour = |count: u32| Limit::new(count, f64::from(count) / QUARTER_HOUR);

        Self {
            creations: per_quarter_hour(5),
            changes: per_quarter_hour(20),
            memberships: per_quarter_hour(30),
            searches: Limit::new(60, 1.0),
            tokens: per_quarter_hour(5),
            resets: per_quarter_hour(5),
            token_changes: per_quarter_hour(30),
            registrations: Limit::new(10, 10.0 / 300.0),
            invocations: Limit::new(30, 6.0),
        }
    }
}

impl App {
    /// Bots do not manage bots.
    fn need_person(&self, user_id: UserId) -> Result<()> {
        let is_person = self
            .facts
            .account(user_id)
            .is_some_and(|account| !account.is_bot);

        if is_person {
            Ok(())
        } else {
            Err(ErrorCode::BotsNativeOnly.into())
        }
    }
}

fn is_own_bot(connection: &Connection, owner_id: UserId, bot_id: UserId) -> Result<bool> {
    let is_own = connection
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM users \
             WHERE id = ?1 AND bot_owner_id = ?2 AND is_bot = 1 AND is_deleted = 0)",
        )?
        .query_row((bot_id, owner_id), |row| row.get(0))?;
    Ok(is_own)
}

/// Refuses with `bot_not_found` whatever is no bot of this person.
fn need_own_bot(connection: &Connection, owner_id: UserId, bot_id: UserId) -> Result<()> {
    if is_own_bot(connection, owner_id, bot_id)? {
        Ok(())
    } else {
        Err(ErrorCode::BotNotFound.into())
    }
}
