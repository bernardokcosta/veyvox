//! What a bot is called, what it says about itself, and which permissions it asks for.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use veyvox_domain::{ids::UserId, permissions::Permissions};
use veyvox_protocol::{Activity, ActivityKind, ErrorCode, Patch, ServerEvent};
use veyvox_store::{
    Write,
    rusqlite::{self, Connection, OptionalExtension, Row, params},
};

use super::need_own_bot;
use crate::{
    App, Failure, Refusal, Result,
    accounts::{
        AVATAR_COLORS, ProfileRow,
        settings::{limited, trim},
        tokens::new_bot_token,
    },
    clock,
    files::Picture,
    hub::Audience,
    webhooks::own_picture,
};

const NAME_MIN: usize = 3;
const NAME_MAX: usize = 32;
const BIO_MAX: usize = 190;
const ACTIVITY_NAME_MAX: usize = 128;
/// Bots one person can have.
const MAX_BOTS: i64 = 10;
/// No password has this hash, so nobody signs in as a bot with one.
const NO_PASSWORD: &str = "!bot";
const SEARCH_MIN: usize = 2;
const SEARCH_MAX: usize = NAME_MAX;
const FOUND_MAX: usize = 25;

const COLUMNS: &str = "users.id, users.username, users.display_name, users.avatar_color, users.avatar, users.bio, \
    users.bot_activity, users.bot_requested_permissions, users.created_at";
const WIDTH: usize = 9;

/// A bot as whoever adds it to a space sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bot {
    /// Its account.
    pub id: UserId,
    /// The name it was made with, which stays.
    pub username: String,
    /// The name it shows.
    pub display_name: Option<String>,
    /// Colour shown instead of a picture.
    pub avatar_color: Option<String>,
    /// Its picture.
    pub avatar: Option<String>,
    /// What it says about itself.
    pub bio: Option<String>,
    /// What it does while it is connected.
    pub activity: Option<BotActivity>,
    /// What it asks for when it is added to a space.
    pub requested_permissions: Permissions,
    /// When it was made.
    pub created_at: i64,
}

/// What a bot does while it is connected, as its owner chose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BotActivity {
    /// What kind of thing.
    #[serde(rename = "type")]
    pub kind: ActivityKind,
    /// What it is called.
    pub name: String,
}

/// A bot that was found by its name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundBot {
    /// The bot.
    #[serde(flatten)]
    pub bot: Bot,
    /// Whose it is, unless they do not want to be found.
    pub owner_username: Option<String>,
}

/// A bot that was just made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NewBot {
    /// The bot.
    pub bot: Bot,
    /// Its first token, which is never shown again.
    pub token: String,
}

/// `PATCH /bots/:id`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct ChangeBot {
    pub display_name: Patch<String>,
    pub avatar: Patch<String>,
    pub bio: Patch<String>,
    pub activity: Patch<Value>,
    pub requested_permissions: Patch<String>,
}

/// A change after it was checked. Its picture is checked when it is stored.
struct Checked {
    display_name: Option<String>,
    avatar: Patch<String>,
    bio: Patch<String>,
    activity: Patch<BotActivity>,
    /// `None`: asks for nothing.
    requested_permissions: Patch<Permissions>,
}

impl Bot {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        let activity: Option<String> = row.get(6)?;
        let requested: Option<Permissions> = row.get(7)?;

        Ok(Self {
            id: row.get(0)?,
            username: row.get(1)?,
            display_name: row.get(2)?,
            avatar_color: row.get(3)?,
            avatar: row.get(4)?,
            bio: row.get(5)?,
            activity: activity
                .and_then(|activity| serde_json::from_str(&activity).ok())
                .and_then(|activity| BotActivity::parse(&activity)),
            requested_permissions: requested.unwrap_or_default() & Permissions::all(),
            created_at: row.get(8)?,
        })
    }

    pub(super) fn load(connection: &Connection, id: UserId) -> Result<Option<Self>> {
        let bot = connection
            .prepare_cached(&format!(
                "SELECT {COLUMNS} FROM users WHERE id = ?1 AND is_bot = 1 AND is_deleted = 0"
            ))?
            .query_row([id], Self::read)
            .optional()?;
        Ok(bot)
    }
}

impl BotActivity {
    /// Reads what an owner sent or what is stored.
    fn parse(sent: &Value) -> Option<Self> {
        let kind = serde_json::from_value(sent.get("type")?.clone()).ok()?;
        let name = sent.get("name")?.as_str()?.trim();
        let is_right = kind != ActivityKind::Streaming
            && (1..=ACTIVITY_NAME_MAX).contains(&name.encode_utf16().count());

        is_right.then(|| Self {
            kind,
            name: name.to_owned(),
        })
    }

    fn into_activity(self) -> Activity {
        Activity {
            kind: self.kind,
            name: self.name,
            details: None,
            state: None,
            timestamps: None,
            playback: None,
            assets: None,
            url: None,
        }
    }
}

impl ChangeBot {
    fn check(self) -> Result<Checked> {
        let display_name = match trim(self.display_name) {
            Patch::Keep => None,
            Patch::Clear => return Err(ErrorCode::DisplayNameEmpty.into()),
            name @ Patch::Set(_) => {
                limited(name, NAME_MAX, ErrorCode::DisplayNameTooLong)?.apply(None)
            }
        };
        let activity = match self.activity {
            Patch::Keep => Patch::Keep,
            Patch::Clear => Patch::Clear,
            Patch::Set(sent) => Patch::Set(BotActivity::parse(&sent).ok_or_else(|| {
                Refusal::new(ErrorCode::BotActivityInvalid).with("max", ACTIVITY_NAME_MAX)
            })?),
        };
        let requested_permissions = match self.requested_permissions {
            Patch::Keep => Patch::Keep,
            Patch::Clear => return Err(ErrorCode::BotPermissionsInvalid.into()),
            Patch::Set(sent) => {
                let asked = parse_defined(&sent).ok_or(ErrorCode::BotPermissionsInvalid)?;
                if asked.is_empty() {
                    Patch::Clear
                } else {
                    Patch::Set(asked)
                }
            }
        };

        let checked = Checked {
            display_name,
            avatar: self.avatar,
            bio: limited(self.bio, BIO_MAX, ErrorCode::BioTooLong)?,
            activity,
            requested_permissions,
        };
        if checked.is_empty() {
            Err(ErrorCode::NoFieldsToUpdate.into())
        } else {
            Ok(checked)
        }
    }
}

impl Checked {
    const fn is_empty(&self) -> bool {
        self.display_name.is_none()
            && !self.avatar.is_change()
            && !self.bio.is_change()
            && !self.activity.is_change()
            && !self.requested_permissions.is_change()
    }
}

/// Permissions as they are written on the wire, if each of them exists.
pub(super) fn parse_defined(text: &str) -> Option<Permissions> {
    Permissions::parse_wire(text)
        .ok()
        .filter(|sent| Permissions::all().contains(*sent))
}

impl App {
    /// The bots of a person, the oldest first.
    ///
    /// # Errors
    ///
    /// Refuses bots with `bots_native_only`.
    pub async fn bots(&self, owner_id: UserId) -> Result<Vec<Bot>> {
        self.need_person(owner_id)?;

        self.store
            .read(move |connection| {
                let bots = connection
                    .prepare_cached(&format!(
                        "SELECT {COLUMNS} FROM users WHERE bot_owner_id = ?1 AND is_bot = 1 AND is_deleted = 0 \
                         ORDER BY created_at, id"
                    ))?
                    .query_map([owner_id], Bot::read)?
                    .collect::<Result<_, _>>()?;
                Ok(bots)
            })
            .await
    }

    /// Bots with `text` in their name, for somebody who wants to add one to a space.
    /// Text that no name could contain finds none.
    ///
    /// # Errors
    ///
    /// Refuses if somebody searches too often.
    pub async fn search_bots(&self, user_id: UserId, text: &str) -> Result<Vec<FoundBot>> {
        self.bot_limits.searches.take(user_id)?;
        let text = text.trim();
        if !(SEARCH_MIN..=SEARCH_MAX).contains(&text.encode_utf16().count()) {
            return Ok(Vec::new());
        }

        let text = text.to_owned();
        self.store
            .read(move |connection| {
                let found = connection
                    .prepare_cached(&format!(
                        "SELECT {COLUMNS}, owners.username FROM users \
                         LEFT JOIN users AS owners \
                           ON owners.id = users.bot_owner_id AND owners.is_deleted = 0 AND owners.discoverable = 1 \
                         WHERE users.is_bot = 1 AND users.is_deleted = 0 AND users.discoverable = 1 \
                           AND instr(lower(users.username), lower(?1)) > 0 \
                         ORDER BY users.username LIMIT {FOUND_MAX}"
                    ))?
                    .query_map([text], |row| {
                        Ok(FoundBot { bot: Bot::read(row)?, owner_username: row.get(WIDTH)? })
                    })?
                    .collect::<Result<_, _>>()?;
                Ok(found)
            })
            .await
    }

    /// Makes a bot with its first token.
    ///
    /// # Errors
    ///
    /// Refuses with `bots_native_only`, `bot_name_invalid`, `bot_limit_reached` or
    /// `username_taken`, and if somebody makes too many at once.
    pub async fn create_bot(&self, owner_id: UserId, name: &str) -> Result<NewBot> {
        self.need_person(owner_id)?;
        self.bot_limits.creations.take(owner_id)?;
        let name = check_name(name)?;

        let id = self.ids.next(UserId::new);
        let (token_id, token, hash) = new_bot_token();
        let color = AVATAR_COLORS
            .get(rand::random_range(0..AVATAR_COLORS.len()))
            .copied();

        let app = self.clone();
        self.store
            .write(move |write| {
                let owned: i64 = write.query_row(
                    "SELECT count(*) FROM users WHERE bot_owner_id = ?1 AND is_bot = 1 AND is_deleted = 0",
                    [owner_id],
                    |row| row.get(0),
                )?;
                if owned >= MAX_BOTS {
                    return Err(Refusal::new(ErrorCode::BotLimitReached).with("max", MAX_BOTS).into());
                }

                let now = clock::now();
                let added = write.execute(
                    "INSERT INTO users (id, username, display_name, password_hash, avatar_color, is_bot, bot_owner_id, \
                       discoverable, created_at) VALUES (?1, ?2, ?2, ?3, ?4, 1, ?5, 1, ?6) ON CONFLICT DO NOTHING",
                    params![id, name, NO_PASSWORD, color, owner_id, now],
                )?;
                if added == 0 {
                    return Err(ErrorCode::UsernameTaken.into());
                }
                write.execute(
                    "INSERT INTO bot_tokens (id, bot_id, token_hash, created_at) VALUES (?1, ?2, ?3, ?4)",
                    params![token_id, id, hash, now],
                )?;
                app.facts.refresh_account(write, id)?;

                let bot = Bot::load(write, id)?.ok_or(ErrorCode::BotNotFound)?;
                Ok::<_, Failure>(NewBot { bot, token })
            })
            .await
    }

    /// Changes a bot and shows it to whoever knows it.
    ///
    /// # Errors
    ///
    /// Refuses with `bots_native_only`, `bot_not_found` or `no_fields_to_update`, and
    /// every value that is not all right.
    pub async fn change_bot(
        &self,
        owner_id: UserId,
        bot_id: UserId,
        change: ChangeBot,
    ) -> Result<Bot> {
        self.need_person(owner_id)?;
        self.bot_limits.changes.take(owner_id)?;

        let app = self.clone();
        self.store
            .write(move |write| {
                need_own_bot(write, owner_id, bot_id)?;
                let change = change.check()?;
                let old = Bot::load(write, bot_id)?.ok_or(ErrorCode::BotNotFound)?;

                app.store_bot(write, owner_id, &old, change)?;
                app.show_bot(write, bot_id)?;
                let new = Bot::load(write, bot_id)?.ok_or(ErrorCode::BotNotFound)?;

                // Whatever its program shows stays, unless its owner chose something else.
                if new.activity != old.activity {
                    let app = app.clone();
                    let activities = new
                        .activity
                        .clone()
                        .into_iter()
                        .map(BotActivity::into_activity)
                        .collect();
                    write.after_commit(move || app.set_activities(bot_id, activities));
                }
                if new.display_name != old.display_name {
                    app.rename_managed_roles(write, bot_id)?;
                }
                Ok::<_, Failure>(new)
            })
            .await
    }

    /// Deletes a bot. What it wrote to others goes as with any account.
    ///
    /// # Errors
    ///
    /// Refuses with `bots_native_only` or `bot_not_found`.
    pub async fn delete_bot(&self, owner_id: UserId, bot_id: UserId) -> Result<()> {
        self.need_person(owner_id)?;

        let app = self.clone();
        self.store
            .write(move |write| {
                need_own_bot(write, owner_id, bot_id)?;
                app.erase(write, bot_id)
            })
            .await
    }

    fn store_bot(
        &self,
        write: &mut Write<'_>,
        owner_id: UserId,
        old: &Bot,
        change: Checked,
    ) -> Result<()> {
        if let Some(sent) = change.avatar.change() {
            own_picture(sent.as_deref())?;
            let new = self.claim_picture(
                write,
                owner_id,
                Picture::Avatar,
                sent.as_deref(),
                old.avatar.as_deref(),
                ErrorCode::AvatarUrlInvalid,
            )?;
            write.execute("UPDATE users SET avatar = ?2 WHERE id = ?1", (old.id, &new))?;
            let replaced = old.avatar.clone().filter(|old| Some(old) != new.as_ref());
            self.discard_files(write, replaced)?;
        }
        if let Some(bio) = change.bio.change() {
            write.execute("UPDATE users SET bio = ?2 WHERE id = ?1", (old.id, bio))?;
        }
        if let Some(activity) = change.activity.change() {
            let activity = activity
                .map(|activity| serde_json::to_string(&activity))
                .transpose()
                .map_err(|error| Failure::Broken(error.to_string()))?;
            write.execute(
                "UPDATE users SET bot_activity = ?2 WHERE id = ?1",
                (old.id, activity),
            )?;
        }
        if let Some(asked) = change.requested_permissions.change() {
            write.execute(
                "UPDATE users SET bot_requested_permissions = ?2 WHERE id = ?1",
                (old.id, asked),
            )?;
        }

        // Clients ignore a profile that is not newer than theirs.
        write.execute(
            "UPDATE users SET display_name = coalesce(?2, display_name), \
             profile_updated_at = max(?3, coalesce(profile_updated_at, 0) + 1) WHERE id = ?1",
            params![old.id, change.display_name, clock::now()],
        )?;
        Ok(())
    }

    /// Shows a bot that changed to whoever knows it, and to itself.
    fn show_bot(&self, write: &mut Write<'_>, bot_id: UserId) -> Result<()> {
        let profile = ProfileRow::load(write, bot_id)?.ok_or(ErrorCode::BotNotFound)?;
        let own = ServerEvent::UserUpdated {
            user: profile.clone().own_view(&self.presence),
        };
        let others = self.facts.acquaintances(bot_id).into_iter().collect();
        let user = profile.view(&self.presence);

        self.announce(
            write,
            Audience::Users(others),
            ServerEvent::UserUpdated { user },
        );
        self.announce(write, Audience::User(bot_id), own);
        Ok(())
    }
}

fn check_name(name: &str) -> Result<String> {
    let name = name.trim().to_lowercase();
    let is_right = (NAME_MIN..=NAME_MAX).contains(&name.len())
        && name
            .bytes()
            .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'_'));

    if is_right {
        Ok(name)
    } else {
        Err(Refusal::new(ErrorCode::BotNameInvalid)
            .with("min", NAME_MIN)
            .with("max", NAME_MAX)
            .into())
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use serde_json::json;

    use super::*;

    #[rstest]
    #[case(json!({ "type": "streaming", "name": "x" }))]
    #[case(json!({ "type": "playing", "name": "   " }))]
    #[case(json!({ "type": "playing", "name": "a".repeat(129) }))]
    #[case(json!({ "type": "playing" }))]
    #[case(json!("playing"))]
    fn an_activity_without_a_kind_or_a_short_name_is_none(#[case] sent: Value) {
        assert_eq!(BotActivity::parse(&sent), None);
    }

    #[rstest]
    #[case::an_undefined_bit("4294967296")]
    #[case::a_name("VIEW_CHANNEL")]
    #[case::a_leading_zero("02")]
    fn permissions_that_do_not_exist_cannot_be_asked_for(#[case] sent: &str) {
        assert_eq!(parse_defined(sent), None);
    }
}
