//! Which games are installed, and where they can be played.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use veyvox_domain::{
    ids::{SpaceId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::{ErrorCode, ServerEvent};
use veyvox_store::{
    Write,
    rusqlite::{self, Connection, OptionalExtension, Row, params},
};

use super::manifest::{Capabilities, Manifest, OptionalPermission, Permission, is_game_id};
use crate::{App, Result, clock, hub::Audience};

const COLUMNS: &str = "id, manifest_url, name, version, previous_version, description, author, license, homepage, \
    min_players, max_players, icon_path, cover_path, capabilities_json, approved_permissions_json, \
    optional_permissions_json, permission_decisions_json, pending_update_json, signing_key, auto_update, \
    enabled_by_default, disabled, status, last_error, manifest_etag, \
    strftime('%Y-%m-%dT%H:%M:%fZ', installed_at / 1000.0, 'unixepoch'), \
    strftime('%Y-%m-%dT%H:%M:%fZ', updated_at / 1000.0, 'unixepoch'), \
    strftime('%Y-%m-%dT%H:%M:%fZ', last_checked_at / 1000.0, 'unixepoch')";

/// Whether a game can be played.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GameStatus {
    /// It is on its way here.
    Installing,
    /// It can.
    Installed,
    /// Something went wrong, see `lastError`.
    Error,
}

impl GameStatus {
    fn parse(text: &str) -> Self {
        match text {
            "installed" => Self::Installed,
            "installing" => Self::Installing,
            _ => Self::Error,
        }
    }
}

/// A version that waits until an admin agrees to what it asks for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingUpdate {
    /// The version.
    pub version: String,
    /// What it asks for that the game does not have yet.
    pub permissions: BTreeSet<Permission>,
}

/// Something a game can do without, and what an admin decided about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Offered {
    /// What.
    pub permission: OptionalPermission,
    /// Whether the game has it.
    pub allowed: bool,
    /// Whether the game asks for it and no admin has said yes or no.
    pub undecided: bool,
}

/// What admins decided about what games can do without.
pub type Decisions = BTreeMap<OptionalPermission, bool>;

/// A game as admins of the instance see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "this is what admins can switch on and off"
)]
pub struct InstalledGame {
    pub id: String,
    pub manifest_url: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub license: String,
    pub homepage: Option<String>,
    pub min_players: i64,
    pub max_players: i64,
    pub capabilities: Capabilities,
    pub auto_update: bool,
    pub enabled_by_default: bool,
    pub status: GameStatus,
    pub last_error: Option<String>,
    pub installed_at: String,
    pub updated_at: String,
    pub last_checked_at: Option<String>,
    pub has_icon: bool,
    pub has_cover: bool,
    /// Whether it is off for the whole instance.
    pub disabled: bool,
    /// What a rollback returns to.
    pub previous_version: Option<String>,
    pub permissions: BTreeSet<Permission>,
    pub optional_permissions: Vec<Offered>,
    pub pending_update: Option<PendingUpdate>,
}

/// A game that is installed, with what only the server needs to know.
#[derive(Debug, Clone)]
pub(super) struct GameRow {
    pub game: InstalledGame,
    pub icon: Option<String>,
    pub cover: Option<String>,
    pub signing_key: Option<String>,
    pub etag: Option<String>,
}

impl GameRow {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        let permissions = known_names(row.get(14)?).unwrap_or_else(|| Permission::LEGACY.into());
        let icon: Option<String> = row.get(11)?;
        let cover: Option<String> = row.get(12)?;
        let asked: Option<BTreeSet<_>> = known_names(row.get(15)?);
        let decided: Decisions = json(Some(row.get(16)?)).unwrap_or_default();

        let game = InstalledGame {
            id: row.get(0)?,
            manifest_url: row.get(1)?,
            name: row.get(2)?,
            version: row.get(3)?,
            previous_version: row.get(4)?,
            description: row.get(5)?,
            author: row.get(6)?,
            license: row.get(7)?,
            homepage: row.get(8)?,
            min_players: row.get(9)?,
            max_players: row.get(10)?,
            capabilities: json(Some(row.get(13)?)).unwrap_or_default(),
            optional_permissions: offered(&permissions, asked.as_ref(), &decided),
            permissions,
            pending_update: json(row.get(17)?),
            auto_update: row.get(19)?,
            enabled_by_default: row.get(20)?,
            disabled: row.get(21)?,
            status: GameStatus::parse(&row.get::<_, String>(22)?),
            last_error: row.get(23)?,
            installed_at: row.get(25)?,
            updated_at: row.get(26)?,
            last_checked_at: row.get(27)?,
            has_icon: icon.is_some(),
            has_cover: cover.is_some(),
        };
        Ok(Self {
            game,
            icon,
            cover,
            signing_key: row.get(18)?,
            etag: row.get(24)?,
        })
    }

    pub(super) fn allows(&self, permission: OptionalPermission) -> bool {
        self.game
            .optional_permissions
            .iter()
            .any(|offered| offered.permission == permission && offered.allowed)
    }
}

fn json<T: DeserializeOwned>(text: Option<String>) -> Option<T> {
    serde_json::from_str(&text?).ok()
}

/// The names in a list that this server knows.
fn known_names<T: DeserializeOwned + Ord>(text: Option<String>) -> Option<BTreeSet<T>> {
    let names: Vec<serde_json::Value> = json(text)?;
    Some(
        names
            .into_iter()
            .filter_map(|name| serde_json::from_value(name).ok())
            .collect(),
    )
}

/// What there is to allow. Games that connect their players from before this was a
/// question do not ask for it, but it can be allowed all the same.
pub(super) fn offered(
    permissions: &BTreeSet<Permission>,
    asked: Option<&BTreeSet<OptionalPermission>>,
    decided: &Decisions,
) -> Vec<Offered> {
    let is_old = asked.is_none() && permissions.contains(&Permission::RealtimeData);
    let old = is_old.then_some(OptionalPermission::RealtimeDirect);

    asked
        .into_iter()
        .flatten()
        .copied()
        .chain(old)
        .map(|permission| Offered {
            permission,
            allowed: decided.get(&permission).copied().unwrap_or_default(),
            undecided: !is_old && !decided.contains_key(&permission),
        })
        .collect()
}

pub(super) fn load(connection: &Connection, game_id: &str) -> Result<Option<GameRow>> {
    let row = connection
        .prepare_cached(&format!(
            "SELECT {COLUMNS} FROM installed_games WHERE id = ?1"
        ))?
        .query_row([game_id], GameRow::read)
        .optional()?;
    Ok(row)
}

pub(super) fn load_all(connection: &Connection) -> Result<Vec<GameRow>> {
    let rows = connection
        .prepare_cached(&format!(
            "SELECT {COLUMNS} FROM installed_games ORDER BY installed_at, id"
        ))?
        .query_map([], GameRow::read)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

/// Whose manifest is at this address.
pub(super) fn load_id_at(connection: &Connection, manifest_url: &str) -> Result<Option<String>> {
    let id = connection
        .prepare_cached("SELECT id FROM installed_games WHERE manifest_url = ?1")?
        .query_row([manifest_url], |row| row.get(0))
        .optional()?;
    Ok(id)
}

/// Where a version comes from, and what replaces it.
pub(super) struct Origin {
    pub manifest_url: String,
    pub etag: Option<String>,
    pub signing_key: Option<String>,
    pub previous_version: Option<String>,
}

/// Makes a version the one that is played.
pub(super) fn store_version(write: &Write<'_>, manifest: &Manifest, origin: &Origin) -> Result<()> {
    write.execute(
        "INSERT INTO installed_games (id, manifest_url, name, version, previous_version, description, author, \
           license, homepage, min_players, max_players, icon_path, cover_path, capabilities_json, \
           approved_permissions_json, optional_permissions_json, bundle_sha256, signing_key, manifest_etag, \
           status, installed_at, updated_at, last_checked_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, \
           'installed', ?20, ?20, ?20) \
         ON CONFLICT (id) DO UPDATE SET name = excluded.name, version = excluded.version, \
           previous_version = excluded.previous_version, description = excluded.description, \
           author = excluded.author, license = excluded.license, homepage = excluded.homepage, \
           min_players = excluded.min_players, max_players = excluded.max_players, \
           icon_path = excluded.icon_path, cover_path = excluded.cover_path, \
           capabilities_json = excluded.capabilities_json, \
           approved_permissions_json = excluded.approved_permissions_json, \
           optional_permissions_json = excluded.optional_permissions_json, \
           bundle_sha256 = excluded.bundle_sha256, signing_key = excluded.signing_key, \
           manifest_etag = excluded.manifest_etag, status = excluded.status, last_error = NULL, \
           pending_update_json = NULL, updated_at = excluded.updated_at, \
           last_checked_at = excluded.last_checked_at",
        params![
            manifest.id,
            origin.manifest_url,
            manifest.name,
            manifest.version,
            origin.previous_version,
            manifest.description,
            manifest.author,
            manifest.license,
            manifest.homepage,
            manifest.min_players.cast_signed(),
            manifest.max_players.cast_signed(),
            manifest.entry.icon,
            manifest.entry.cover,
            text_of(&manifest.capabilities),
            text_of(&manifest.permissions()),
            manifest.optional_permissions.as_ref().map(text_of),
            manifest.bundle.sha256,
            origin.signing_key,
            origin.etag,
            clock::now(),
        ],
    )?;
    Ok(())
}

pub(super) fn text_of(value: &impl Serialize) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

/// Adds what an admin decided to what was decided before.
pub(super) fn store_decisions(
    write: &Write<'_>,
    game_id: &str,
    decisions: &Decisions,
) -> Result<()> {
    write.execute(
        "UPDATE installed_games SET permission_decisions_json = json_patch(permission_decisions_json, ?2) \
         WHERE id = ?1",
        (game_id, text_of(decisions)),
    )?;
    Ok(())
}

/// Whether a game can be played in a space.
pub(super) fn is_enabled(
    connection: &Connection,
    space_id: SpaceId,
    game: &InstalledGame,
) -> Result<bool> {
    let is_playable = game.status == GameStatus::Installed && !game.disabled;
    Ok(is_playable && choice(connection, space_id, &game.id)?.unwrap_or(game.enabled_by_default))
}

fn choice(connection: &Connection, space_id: SpaceId, game_id: &str) -> Result<Option<bool>> {
    let choice = connection
        .prepare_cached(
            "SELECT enabled FROM space_enabled_games WHERE space_id = ?1 AND game_id = ?2",
        )?
        .query_row((space_id, game_id), |row| row.get(0))
        .optional()?;
    Ok(choice)
}

/// A game that can be played.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct AvailableGame {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub min_players: i64,
    pub max_players: i64,
    pub capabilities: Capabilities,
    pub icon_url: String,
    pub cover_url: String,
}

/// A game that a space can switch on and off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpaceGame {
    /// The game.
    #[serde(flatten)]
    pub game: AvailableGame,
    /// Whether it is on in the space.
    pub enabled: bool,
    /// Whether it is on where nobody chose.
    pub enabled_by_default: bool,
    /// Whether it can be played at all.
    pub status: GameStatus,
}

impl SpaceGame {
    fn new(game: InstalledGame, choice: Option<bool>) -> Self {
        // Nothing else that a version can contain means something in an address.
        let version = game.version.replace('+', "%2B");
        let address = |what: &str| format!("/api/games/{}/{what}?v={version}", game.id);

        Self {
            enabled: choice.unwrap_or(game.enabled_by_default),
            enabled_by_default: game.enabled_by_default,
            status: game.status,
            game: AvailableGame {
                icon_url: address("icon"),
                cover_url: address("cover"),
                id: game.id,
                name: game.name,
                version: game.version,
                description: game.description,
                author: game.author,
                min_players: game.min_players,
                max_players: game.max_players,
                capabilities: game.capabilities,
            },
        }
    }
}

/// What a space can choose from: every game that is not off for the instance.
fn load_for_space(connection: &Connection, space_id: SpaceId) -> Result<Vec<SpaceGame>> {
    load_all(connection)?
        .into_iter()
        .map(|row| row.game)
        .filter(|game| !game.disabled)
        .map(|game| {
            let choice = choice(connection, space_id, &game.id)?;
            Ok(SpaceGame::new(game, choice))
        })
        .collect()
}

impl App {
    /// Every game of the instance, for admins.
    ///
    /// # Errors
    ///
    /// Refuses with `forbidden`.
    pub async fn installed_games(&self, user_id: UserId) -> Result<Vec<InstalledGame>> {
        self.require_admin(user_id)?;
        let rows = self.store.read(load_all).await?;
        Ok(rows.into_iter().map(|row| row.game).collect())
    }

    /// The games a space can choose from, for people who manage it.
    ///
    /// # Errors
    ///
    /// Refuses with `space_not_found` or `missing_permission`.
    pub async fn games_of_space(
        &self,
        user_id: UserId,
        space_id: SpaceId,
    ) -> Result<Vec<SpaceGame>> {
        self.space_with(user_id, space_id, Permissions::MANAGE_SPACE)?;
        self.store
            .read(move |connection| load_for_space(connection, space_id))
            .await
    }

    /// Switches a game on or off in a space.
    ///
    /// # Errors
    ///
    /// Refuses with `space_not_found`, `missing_permission` or `game_not_found`.
    pub async fn set_game_enabled(
        &self,
        user_id: UserId,
        space_id: SpaceId,
        game_id: String,
        is_enabled: bool,
    ) -> Result<SpaceGame> {
        self.space_with(user_id, space_id, Permissions::MANAGE_SPACE)?;
        let app = self.clone();
        self.store
            .write(move |write| {
                let row = load(write, &game_id)?.ok_or(ErrorCode::GameNotFound)?;
                write.execute(
                    "INSERT INTO space_enabled_games (space_id, game_id, enabled, updated_at) \
                     VALUES (?1, ?2, ?3, ?4) ON CONFLICT (space_id, game_id) \
                     DO UPDATE SET enabled = excluded.enabled, updated_at = excluded.updated_at",
                    params![space_id, game_id, is_enabled, clock::now()],
                )?;
                app.announce(
                    write,
                    Audience::Space(space_id),
                    ServerEvent::SpaceGamesUpdated { space_id },
                );
                Ok(SpaceGame::new(row.game, Some(is_enabled)))
            })
            .await
    }

    /// The games that can be played in a space, for the people in it.
    ///
    /// # Errors
    ///
    /// Refuses with `forbidden`.
    pub async fn available_games(
        &self,
        user_id: UserId,
        space_id: SpaceId,
    ) -> Result<Vec<AvailableGame>> {
        self.require_player(user_id, space_id)?;
        let games = self
            .store
            .read(move |connection| load_for_space(connection, space_id))
            .await?;
        Ok(games
            .into_iter()
            .filter(|game| game.status == GameStatus::Installed && game.enabled)
            .map(|game| game.game)
            .collect())
    }

    /// Games are for people who are in the space.
    pub(super) fn require_player(&self, user_id: UserId, space_id: SpaceId) -> Result<()> {
        let is_member = self
            .facts
            .space(space_id)
            .is_some_and(|space| space.members.contains_key(&user_id));
        if is_member && self.is_person(user_id) {
            Ok(())
        } else {
            Err(ErrorCode::Forbidden.into())
        }
    }

    pub(super) fn is_person(&self, user_id: UserId) -> bool {
        self.facts
            .account(user_id)
            .is_some_and(|account| !account.is_bot)
    }

    /// The games of the instance changed: every space looks again.
    pub(super) async fn tell_games_changed(&self) -> Result<()> {
        let ids: Vec<SpaceId> = self
            .store
            .read(|connection| {
                let ids = connection
                    .prepare_cached("SELECT id FROM spaces")?
                    .query_map([], |row| row.get(0))?
                    .collect::<rusqlite::Result<_>>()?;
                Ok::<_, crate::Failure>(ids)
            })
            .await?;
        for space_id in ids {
            self.hub.publish(
                &Audience::Space(space_id),
                &ServerEvent::SpaceGamesUpdated { space_id },
            );
        }
        Ok(())
    }
}

/// An id somebody asks about, if it can be one.
pub(super) fn game_id(id: &str) -> Result<()> {
    if is_game_id(id) {
        Ok(())
    } else {
        Err(ErrorCode::GameNotFound.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIRECT: OptionalPermission = OptionalPermission::RealtimeDirect;

    fn realtime() -> BTreeSet<Permission> {
        [Permission::RealtimeData].into()
    }

    #[test]
    fn what_a_game_asks_for_is_off_and_undecided_until_an_admin_says_something() {
        let asked = [DIRECT].into();
        let ask = |decided: &Decisions| {
            let offered = offered(&realtime(), Some(&asked), decided);
            offered
                .iter()
                .map(|one| (one.allowed, one.undecided))
                .collect::<Vec<_>>()
        };

        assert_eq!(ask(&Decisions::new()), [(false, true)]);
        assert_eq!(ask(&[(DIRECT, false)].into()), [(false, false)]);
        assert_eq!(ask(&[(DIRECT, true)].into()), [(true, false)]);
    }

    #[test]
    fn a_game_from_before_the_question_can_be_allowed_what_it_does_not_ask_for() {
        let decided = Decisions::new();

        let old = offered(&realtime(), None, &decided);
        assert_eq!((old[0].allowed, old[0].undecided), (false, false));

        assert_eq!(
            offered(&realtime(), Some(&BTreeSet::new()), &decided).len(),
            0
        );
        assert_eq!(offered(&BTreeSet::new(), None, &decided).len(), 0);
    }

    #[test]
    fn a_name_that_is_not_known_any_more_is_left_out() {
        let names = known_names(Some(r#"["ranking.read", "files.read", 1]"#.to_owned()));
        assert_eq!(names, Some([Permission::RankingRead].into()));
        assert_eq!(known_names::<Permission>(Some("oops".to_owned())), None);
    }
}
