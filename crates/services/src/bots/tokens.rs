//! The tokens a bot signs in with, seen from its owner. How they are checked is in
//! [`accounts::tokens`](crate::accounts::tokens).

use serde::Serialize;
use veyvox_domain::ids::UserId;
use veyvox_protocol::ErrorCode;
use veyvox_store::{
    Write,
    rusqlite::{Connection, params},
};

use super::need_own_bot;
use crate::{App, Failure, Refusal, Result, accounts::tokens::new_bot_token, clock};

/// Tokens a bot can have at once.
const MAX_TOKENS: usize = 5;
const NAME_MAX: usize = 32;

/// A token, without what it proves itself with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BotToken {
    /// Its id, which is also part of the token.
    pub id: String,
    /// What its owner calls it.
    pub name: Option<String>,
    /// When it was made.
    pub created_at: i64,
    /// When it was last used, to the minute.
    pub last_used_at: Option<i64>,
}

/// Every token of a bot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BotTokens {
    /// The tokens, the oldest first.
    pub tokens: Vec<BotToken>,
    /// Whether it still uses what bots had before there were tokens.
    pub legacy: bool,
}

/// A token that was just made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NewBotToken {
    /// What the owner sees of it from now on.
    #[serde(flatten)]
    pub shown: BotToken,
    /// The whole token, which is never shown again.
    pub token: String,
}

impl App {
    /// The tokens of a bot.
    ///
    /// # Errors
    ///
    /// Refuses with `bots_native_only` or `bot_not_found`.
    pub async fn bot_tokens(&self, owner_id: UserId, bot_id: UserId) -> Result<BotTokens> {
        self.need_person(owner_id)?;
        self.bot_limits.token_changes.take(owner_id)?;

        self.store
            .read(move |connection| {
                need_own_bot(connection, owner_id, bot_id)?;
                let tokens = load(connection, bot_id)?;
                Ok(BotTokens {
                    legacy: tokens.is_empty() && has_old_sessions(connection, bot_id)?,
                    tokens,
                })
            })
            .await
    }

    /// Makes another token for a bot. The first one ends what the bot had before
    /// there were tokens.
    ///
    /// # Errors
    ///
    /// Refuses with `bots_native_only`, `bot_not_found`, `bot_token_name_invalid` or
    /// `bot_token_limit_reached`, and if somebody makes too many at once.
    pub async fn create_bot_token(
        &self,
        owner_id: UserId,
        bot_id: UserId,
        name: Option<String>,
    ) -> Result<NewBotToken> {
        self.need_person(owner_id)?;
        self.bot_limits.tokens.take(owner_id)?;

        let app = self.clone();
        self.store
            .write(move |write| {
                need_own_bot(write, owner_id, bot_id)?;
                let name = name.as_deref().map(check_name).transpose()?;
                let held = load(write, bot_id)?.len();
                if held >= MAX_TOKENS {
                    return Err(Refusal::new(ErrorCode::BotTokenLimitReached)
                        .with("max", MAX_TOKENS)
                        .into());
                }

                let made = insert(write, bot_id, name)?;
                app.facts.refresh_account(write, bot_id)?;
                if held == 0 {
                    app.end_sessions(write, bot_id);
                }
                Ok::<_, Failure>(made)
            })
            .await
    }

    /// Ends one token. The bot's connections end with it, because they do not know
    /// which token let them in; programs with another one come back.
    ///
    /// # Errors
    ///
    /// Refuses with `bots_native_only`, `bot_not_found` or `bot_token_not_found`.
    pub async fn delete_bot_token(
        &self,
        owner_id: UserId,
        bot_id: UserId,
        token_id: String,
    ) -> Result<()> {
        self.need_person(owner_id)?;
        self.bot_limits.token_changes.take(owner_id)?;

        let app = self.clone();
        self.store
            .write(move |write| {
                need_own_bot(write, owner_id, bot_id)?;
                let deleted = write.execute(
                    "DELETE FROM bot_tokens WHERE id = ?1 AND bot_id = ?2",
                    (token_id, bot_id),
                )?;
                if deleted == 0 {
                    return Err(ErrorCode::BotTokenNotFound.into());
                }

                if load(write, bot_id)?.is_empty() {
                    end_old_sessions(write, bot_id)?;
                }
                app.facts.refresh_account(write, bot_id)?;
                app.end_sessions(write, bot_id);
                Ok::<_, Failure>(())
            })
            .await
    }

    /// Ends whatever a bot signs in with, and makes one new token.
    ///
    /// # Errors
    ///
    /// Refuses with `bots_native_only` or `bot_not_found`, and if somebody does it too
    /// often.
    pub async fn reset_bot_tokens(&self, owner_id: UserId, bot_id: UserId) -> Result<String> {
        self.need_person(owner_id)?;
        self.bot_limits.resets.take(owner_id)?;

        let app = self.clone();
        self.store
            .write(move |write| {
                need_own_bot(write, owner_id, bot_id)?;
                write.execute("DELETE FROM bot_tokens WHERE bot_id = ?1", [bot_id])?;
                end_old_sessions(write, bot_id)?;
                let made = insert(write, bot_id, None)?;

                app.facts.refresh_account(write, bot_id)?;
                app.end_sessions(write, bot_id);
                Ok::<_, Failure>(made.token)
            })
            .await
    }

    fn end_sessions(&self, write: &mut Write<'_>, bot_id: UserId) {
        let app = self.clone();
        write.after_commit(move || app.sign_out(bot_id));
    }
}

/// Without a token a bot could use what it had before there were any. That is over.
fn end_old_sessions(write: &Write<'_>, bot_id: UserId) -> Result<()> {
    write.execute(
        "UPDATE users SET password_changed_at = ?2 WHERE id = ?1",
        (bot_id, clock::now()),
    )?;
    Ok(())
}

/// Whether a bot can still sign in the way it did before there were tokens.
fn has_old_sessions(connection: &Connection, bot_id: UserId) -> Result<bool> {
    let has_old = connection
        .prepare_cached("SELECT 1 FROM users WHERE id = ?1 AND password_changed_at IS NULL")?
        .exists([bot_id])?;
    Ok(has_old)
}

fn insert(write: &Write<'_>, bot_id: UserId, name: Option<String>) -> Result<NewBotToken> {
    let (id, token, hash) = new_bot_token();
    let created_at = clock::now();
    write.execute(
        "INSERT INTO bot_tokens (id, bot_id, token_hash, name, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, bot_id, hash, name, created_at],
    )?;
    Ok(NewBotToken {
        shown: BotToken {
            id,
            name,
            created_at,
            last_used_at: None,
        },
        token,
    })
}

fn load(connection: &Connection, bot_id: UserId) -> Result<Vec<BotToken>> {
    let tokens = connection
        .prepare_cached(
            "SELECT id, name, created_at, last_used_at FROM bot_tokens WHERE bot_id = ?1 ORDER BY created_at, id",
        )?
        .query_map([bot_id], |row| {
            Ok(BotToken {
                id: row.get(0)?,
                name: row.get(1)?,
                created_at: row.get(2)?,
                last_used_at: row.get(3)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(tokens)
}

fn check_name(name: &str) -> Result<String> {
    let name = name.trim();
    if (1..=NAME_MAX).contains(&name.encode_utf16().count()) {
        Ok(name.to_owned())
    } else {
        Err(Refusal::new(ErrorCode::BotTokenNameInvalid)
            .with("max", NAME_MAX)
            .into())
    }
}
