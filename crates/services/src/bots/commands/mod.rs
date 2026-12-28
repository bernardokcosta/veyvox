//! Commands: what people can tell a bot by typing `/`, and in which chat.

mod call;
mod chat;
mod check;
mod definition;
mod interactions;

use serde::Serialize;
use serde_json::Value;
use veyvox_domain::ids::{ItemId, UserId};
use veyvox_protocol::ErrorCode;
use veyvox_store::rusqlite::{self, Connection, Row, params};

pub use self::{
    chat::InChat,
    definition::{Choice, ChoiceValue, Command, CommandOption, OptionKind},
    interactions::{Answered, EphemeralReply, Invocation, Invoked, Response},
};
use crate::{App, Failure, Result, clock};

/// The longest text somebody can give to a command.
const TEXT_MAX: usize = 2000;

const COLUMNS: &str = "id, bot_id, name, description, options, required_permissions, updated_at";

/// A command somebody can use in a chat, and whose it is.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Offered {
    /// The command, without the steps that are not for them.
    #[serde(flatten)]
    pub command: Command,
    /// The bot.
    pub bot: CommandBot,
}

/// A bot next to one of its commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct CommandBot {
    pub id: UserId,
    pub username: String,
    pub display_name: Option<String>,
    pub avatar: Option<String>,
    pub avatar_color: Option<String>,
}

fn read(row: &Row<'_>) -> rusqlite::Result<Command> {
    let options: String = row.get(4)?;
    Ok(Command {
        id: row.get(0)?,
        bot_id: row.get(1)?,
        name: row.get(2)?,
        description: row.get(3)?,
        // Only what was checked is stored.
        options: serde_json::from_str(&options).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, error.into())
        })?,
        required_permissions: row.get(5)?,
        updated_at: row.get(6)?,
    })
}

fn load(connection: &Connection, bot_id: UserId) -> Result<Vec<Command>> {
    let commands = connection
        .prepare_cached(&format!(
            "SELECT {COLUMNS} FROM bot_commands WHERE bot_id = ?1 ORDER BY name"
        ))?
        .query_map([bot_id], read)?
        .collect::<Result<_, _>>()?;
    Ok(commands)
}

impl App {
    /// Only a bot has commands and answers to them.
    fn need_bot(&self, user_id: UserId) -> Result<()> {
        let is_bot = self
            .facts
            .account(user_id)
            .is_some_and(|account| account.is_bot);

        if is_bot {
            Ok(())
        } else {
            Err(ErrorCode::BotAccountRequired.into())
        }
    }

    /// The commands of a bot, for the bot.
    ///
    /// # Errors
    ///
    /// Refuses with `bot_account_required`.
    pub async fn own_commands(&self, bot_id: UserId) -> Result<Vec<Command>> {
        self.need_bot(bot_id)?;

        self.store
            .read(move |connection| load(connection, bot_id))
            .await
    }

    /// Replaces every command of a bot. One that keeps its name keeps its id.
    ///
    /// # Errors
    ///
    /// Refuses with `bot_account_required`, or with `validation_failed`, which names the
    /// field and what is wrong with it.
    pub async fn replace_commands(&self, bot_id: UserId, sent: &Value) -> Result<Vec<Command>> {
        self.need_bot(bot_id)?;
        self.bot_limits.registrations.take(bot_id)?;
        let commands = check::commands(sent)?
            .into_iter()
            .map(|command| {
                let options = serde_json::to_string(&command.options)
                    .map_err(|error| Failure::Broken(error.to_string()))?;
                Ok((self.ids.next(ItemId::new), command, options))
            })
            .collect::<Result<Vec<_>>>()?;

        self.store
            .write(move |write| {
                let names: Vec<_> = commands.iter().map(|(_, command, _)| &command.name).collect();
                let names = serde_json::to_string(&names)
                    .map_err(|error| Failure::Broken(error.to_string()))?;
                write.execute(
                    "DELETE FROM bot_commands WHERE bot_id = ?1 AND name NOT IN (SELECT value FROM json_each(?2))",
                    (bot_id, names),
                )?;

                let now = clock::now();
                for (id, command, options) in commands {
                    write.execute(
                        "INSERT INTO bot_commands (id, bot_id, name, description, options, required_permissions, updated_at) \
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) \
                         ON CONFLICT (bot_id, name) DO UPDATE SET description = excluded.description, \
                           options = excluded.options, required_permissions = excluded.required_permissions, \
                           updated_at = excluded.updated_at",
                        params![id, bot_id, command.name, command.description, options, command.required_permissions, now],
                    )?;
                }
                load(write, bot_id)
            })
            .await
    }

    /// The commands somebody can use in a chat.
    ///
    /// # Errors
    ///
    /// Refuses whoever does not see the chat.
    pub async fn chat_commands(&self, user_id: UserId, chat: &InChat) -> Result<Vec<Offered>> {
        let chat = self.chat_to_see(user_id, chat)?;
        let held = chat.held(self, user_id);
        let bots = chat.bots(self);

        self.store
            .read(move |connection| {
                let mut offered = Vec::new();
                for bot_id in bots {
                    let bot = load_bot(connection, bot_id)?;
                    for mut command in load(connection, bot_id)? {
                        let options = std::mem::take(&mut command.options);
                        if let Some(options) =
                            call::visible(options, command.required_permissions, held)
                        {
                            command.options = options;
                            offered.push(Offered {
                                command,
                                bot: bot.clone(),
                            });
                        }
                    }
                }
                offered.sort_by(|one, other| {
                    (&one.command.name, &one.bot.username)
                        .cmp(&(&other.command.name, &other.bot.username))
                });
                Ok(offered)
            })
            .await
    }
}

fn load_bot(connection: &Connection, id: UserId) -> Result<CommandBot> {
    let bot = connection
        .prepare_cached(
            "SELECT username, display_name, avatar, avatar_color FROM users WHERE id = ?1",
        )?
        .query_row([id], |row| {
            Ok(CommandBot {
                id,
                username: row.get(0)?,
                display_name: row.get(1)?,
                avatar: row.get(2)?,
                avatar_color: row.get(3)?,
            })
        })?;
    Ok(bot)
}
