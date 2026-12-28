//! Brings games here, keeps them up to date and takes them away.
//!
//! Only admins do this, because a game is somebody else's program. They decide on what
//! the manifest says: an update that needs more than the game has waits for them. What
//! a game can do without does not hold anything up: it is off until an admin allows it.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use tokio::{
    fs,
    task::{self, JoinError},
    time::timeout,
};
use veyvox_domain::ids::UserId;
use veyvox_protocol::ErrorCode;
use veyvox_store::{
    Write,
    rusqlite::{self, params},
};

use super::{
    archive,
    library::{
        self, Decisions, GameRow, GameStatus, InstalledGame, Origin, PendingUpdate,
        game_id as check_id,
    },
    manifest::{
        Entry, Manifest, OptionalPermission, Permission, Version as Release, is_web_address,
    },
    runtime::{Files, Loaded, Version},
};
use crate::{App, Failure, Refusal, Result, accounts::tokens::to_hex, clock, outbound::Wish};

const MAX_MANIFEST: usize = 512_000;
const MANIFEST_TIME: Duration = Duration::from_secs(15);
const BUNDLE_TIME: Duration = Duration::from_mins(1);
/// The manifest of a version, in its directory.
const STORED_MANIFEST: &str = ".veyvox-manifest.json";
/// Pages of a game are in here.
const WEB: &str = "web";
const NOT_MODIFIED: u16 = 304;
const WRONG_SIGNER: &str =
    "The manifest is not signed with the key this game was signed with before";
/// Windows can hold a file for a moment after somebody read it.
const REMOVAL_TRIES: u32 = 5;
const REMOVAL_WAIT: Duration = Duration::from_millis(100);

/// What a game asks for, for an admin to decide on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct InstallPreview {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    /// What it needs.
    pub permissions: BTreeSet<Permission>,
    /// What it can do without, which is off unless it is allowed.
    pub optional_permissions: BTreeSet<OptionalPermission>,
    pub signed: bool,
    /// The manifest this is about, for installing exactly that.
    pub manifest_hash: String,
}

/// What to install.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InstallRequest {
    /// Where its manifest is.
    pub manifest_url: String,
    /// Which manifest the admin saw. Another one is not installed.
    #[serde(default)]
    pub manifest_hash: Option<String>,
    /// What the admin decided about what it can do without.
    #[serde(default)]
    pub optional_permissions: Decisions,
}

/// What an admin changes about a game.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[expect(missing_docs, reason = "the names say it")]
pub struct GameChange {
    #[serde(default)]
    pub auto_update: Option<bool>,
    #[serde(default)]
    pub enabled_by_default: Option<bool>,
    /// Whether it is off for the whole instance.
    #[serde(default)]
    pub disabled: Option<bool>,
    /// What it may do of what it can do without. Counts for rooms opened from then on.
    #[serde(default)]
    pub optional_permissions: Option<Decisions>,
}

/// A manifest as it was found.
struct Found {
    manifest: Manifest,
    etag: Option<String>,
    hash: String,
    signing_key: Option<String>,
}

/// A game that a new instance has.
struct DefaultGame<'a> {
    id: &'static str,
    name: &'static str,
    /// Its bit in `default_games_seeded`. A game that was removed does not come back.
    bit: i64,
    manifest_url: Option<&'a str>,
}

fn refused(code: ErrorCode, reason: impl Into<String>) -> Failure {
    Refusal::new(code).with("reason", reason.into()).into()
}

/// Games from the outside have the reason in their refusal, and only that is stored.
fn reason_of(failure: &Failure) -> String {
    match failure {
        Failure::Refused(refusal) => refusal
            .details
            .get("reason")
            .and_then(|reason| reason.as_str())
            .unwrap_or_else(|| refusal.code.text())
            .to_owned(),
        other => other.to_string(),
    }
}

fn files_of(manifest: &Manifest) -> Files {
    Files {
        server: manifest.entry.server.clone(),
        icon: Some(manifest.entry.icon.clone()),
        cover: Some(manifest.entry.cover.clone()),
        simulation: manifest.entry.simulation.clone(),
    }
}

async fn stored_manifest(directory: &Path) -> Option<Manifest> {
    let text = fs::read(directory.join(STORED_MANIFEST)).await.ok()?;
    Manifest::parse(&text).ok()
}

async fn is_file(path: Option<PathBuf>) -> bool {
    match path {
        Some(path) => fs::metadata(path).await.is_ok_and(|file| file.is_file()),
        None => false,
    }
}

async fn remove(directory: PathBuf) -> std::io::Result<()> {
    let remove = move || {
        let mut tries = 1;
        loop {
            match archive::remove(&directory) {
                Err(_) if tries < REMOVAL_TRIES => {
                    tries += 1;
                    std::thread::sleep(REMOVAL_WAIT);
                }
                result => return result,
            }
        }
    };
    task::spawn_blocking(remove)
        .await
        .unwrap_or_else(|error: JoinError| Err(error.into()))
}

/// Refuses an id or an address that is taken. A game that could not be installed can
/// be tried again from the same address.
fn check_free(
    connection: &rusqlite::Connection,
    manifest_url: &str,
    game_id: &str,
) -> Result<Option<GameRow>> {
    let taken = |by: &str| {
        refused(
            ErrorCode::GameAlreadyInstalled,
            format!("\"{by}\" is installed"),
        )
    };

    let row = library::load(connection, game_id)?;
    if let Some(GameRow { game, .. }) = &row
        && (game.manifest_url != manifest_url || game.status == GameStatus::Installed)
    {
        return Err(taken(game_id));
    }
    match library::load_id_at(connection, manifest_url)? {
        Some(other) if other != game_id => Err(taken(&other)),
        _ => Ok(row),
    }
}

impl App {
    /// Shows what a game asks for. Nothing of it is brought here.
    ///
    /// # Errors
    ///
    /// Refuses with `forbidden`, `game_manifest_invalid` or `game_already_installed`.
    pub async fn preview_game(
        &self,
        user_id: UserId,
        manifest_url: String,
    ) -> Result<InstallPreview> {
        self.require_admin(user_id)?;
        let found = self.find_manifest(&manifest_url).await?;
        let id = found.manifest.id.clone();
        self.store
            .read(move |connection| check_free(connection, &manifest_url, &id))
            .await?;

        let manifest = found.manifest;
        let permissions = manifest.permissions();
        Ok(InstallPreview {
            optional_permissions: library::offered(
                &permissions,
                manifest.optional_permissions.as_ref(),
                &Decisions::new(),
            )
            .into_iter()
            .map(|offered| offered.permission)
            .collect(),
            permissions,
            id: manifest.id,
            name: manifest.name,
            version: manifest.version,
            description: manifest.description,
            author: manifest.author,
            signed: found.signing_key.is_some(),
            manifest_hash: found.hash,
        })
    }

    /// Installs a game.
    ///
    /// # Errors
    ///
    /// Refuses like [`preview_game`](Self::preview_game), with `game_manifest_changed` if
    /// the manifest is not the one the admin saw, and with `game_bundle_invalid` if the
    /// package is not what the manifest says or does not start.
    pub async fn install_game(
        &self,
        user_id: UserId,
        request: InstallRequest,
    ) -> Result<InstalledGame> {
        self.require_admin(user_id)?;
        let app = self.clone();
        self.finish(async move {
            let game = app.install(request).await?;
            app.tell_games_changed().await?;
            Ok(game)
        })
        .await
    }

    async fn install(&self, request: InstallRequest) -> Result<InstalledGame> {
        let InstallRequest {
            manifest_url,
            manifest_hash,
            optional_permissions,
        } = request;
        let found = self.find_manifest(&manifest_url).await?;
        if manifest_hash.is_some_and(|hash| hash != found.hash) {
            return Err(ErrorCode::GameManifestChanged.into());
        }

        let manifest = found.manifest;
        let game_id = manifest.id.clone();
        let _change = self.games.change(&game_id).await;
        let (id, url) = (game_id.clone(), manifest_url.clone());
        let row = self
            .store
            .read(move |connection| check_free(connection, &url, &id))
            .await?;
        let old_key = row.and_then(|row| row.signing_key);
        if old_key.is_some() && old_key != found.signing_key {
            return Err(refused(ErrorCode::GameBundleInvalid, WRONG_SIGNER));
        }

        let version = self
            .bring(&manifest)
            .await
            .map_err(|reason| refused(ErrorCode::GameBundleInvalid, reason))?;
        self.unload(&game_id).await;
        let name = manifest.name.clone();
        let origin = Origin {
            manifest_url,
            etag: found.etag,
            signing_key: found.signing_key,
            previous_version: None,
        };
        let game = self
            .change_row(&game_id, move |write, _| {
                library::store_version(write, &manifest, &origin)?;
                library::store_decisions(write, &manifest.id, &optional_permissions)
            })
            .await?;
        self.games.state.lock().games.insert(
            game_id,
            Loaded {
                name,
                is_off: game.disabled,
                active: version,
                previous: None,
                leaving: Vec::new(),
            },
        );
        Ok(game)
    }

    /// Installs the newest version of a game, if there is one. If it needs more than the
    /// game has and than is `granted`, that is only written down for an admin.
    ///
    /// # Errors
    ///
    /// Refuses with `forbidden`, `game_not_found` or `game_update_failed`.
    pub async fn update_game(
        &self,
        user_id: UserId,
        game_id: String,
        granted: BTreeSet<Permission>,
    ) -> Result<InstalledGame> {
        self.require_admin(user_id)?;
        check_id(&game_id)?;
        let app = self.clone();
        self.finish(async move {
            let game = app.update(&game_id, &granted).await?;
            app.tell_games_changed().await?;
            Ok(game)
        })
        .await
    }

    async fn update(&self, game_id: &str, granted: &BTreeSet<Permission>) -> Result<InstalledGame> {
        let _change = self.games.change(game_id).await;
        let row = self.game_row(game_id).await?;
        let game = &row.game;
        let is_installed = game.status == GameStatus::Installed;

        let known = row.etag.as_deref().filter(|_| is_installed);
        let found = match self.fetch_manifest(&game.manifest_url, known).await {
            Ok(Some(found)) => found,
            Ok(None) => return self.nothing_new(game_id, row.etag.clone()).await,
            Err(reason) => return Err(self.update_failed(game_id, reason).await),
        };
        let manifest = found.manifest;
        if manifest.id != game_id {
            let reason = format!("The manifest is of another game, \"{}\"", manifest.id);
            return Err(self.update_failed(game_id, reason).await);
        }
        let is_loaded = self.games.active(game_id).is_some();
        let is_repair = !is_installed || !is_loaded;
        if !is_repair && !Release::is_newer(&manifest.version, &game.version) {
            return self.nothing_new(game_id, found.etag).await;
        }
        // The first signed version decides who publishes the ones after it.
        if row.signing_key.is_some() && row.signing_key != found.signing_key {
            return Err(self.update_failed(game_id, WRONG_SIGNER.to_owned()).await);
        }

        let added: BTreeSet<_> = manifest
            .permissions()
            .difference(&game.permissions)
            .copied()
            .collect();
        if !added.is_subset(granted) {
            let pending = PendingUpdate {
                version: manifest.version,
                permissions: added,
            };
            // Its mark is not stored: whoever agrees has to see this manifest again.
            return self
                .change_row(game_id, move |write, id| {
                    write.execute(
                        "UPDATE installed_games SET pending_update_json = ?2, last_checked_at = ?3 WHERE id = ?1",
                        params![id, library::text_of(&pending), clock::now()],
                    )?;
                    Ok(())
                })
                .await;
        }

        // Busy while it is looked at, so that it is not removed meanwhile.
        let here = self.games.version(game_id, &manifest.version);
        let _busy = here.as_ref().map(|version| version.busy());
        let next = match &here {
            Some(here) if !is_repair && self.has_same_files(here, &manifest).await => {
                Arc::clone(here)
            }
            _ => match self.bring(&manifest).await {
                Ok(version) => version,
                Err(reason) => return Err(self.update_failed(game_id, reason).await),
            },
        };

        // A rollback returns to what is replaced, except if that was broken: then the
        // last good one stays.
        let previous = Some(&game.version)
            .filter(|version| is_installed && **version != manifest.version)
            .or(game.previous_version.as_ref())
            .filter(|version| **version != manifest.version)
            .filter(|version| self.games.version(game_id, version).is_some())
            .cloned();
        let origin = Origin {
            manifest_url: game.manifest_url.clone(),
            etag: found.etag,
            signing_key: found.signing_key,
            previous_version: previous.clone(),
        };
        let name = manifest.name.clone();
        let game = self
            .change_row(game_id, move |write, _| {
                library::store_version(write, &manifest, &origin)
            })
            .await?;
        self.activate(&game, name, next, previous.as_deref()).await;
        Ok(game)
    }

    /// Lets new rooms run `next`.
    async fn activate(
        &self,
        game: &InstalledGame,
        name: String,
        next: Arc<Version>,
        previous: Option<&str>,
    ) {
        let replaced = {
            let mut state = self.games.state.lock();
            if let Some(loaded) = state.games.get_mut(&game.id) {
                loaded.name = name;
                loaded.activate(next, previous)
            } else {
                let loaded = Loaded {
                    name,
                    is_off: game.disabled,
                    active: next,
                    previous: None,
                    leaving: Vec::new(),
                };
                state.games.insert(game.id.clone(), loaded);
                None
            }
        };
        if let Some(replaced) = replaced {
            self.stop_game(&replaced, true).await;
        }
        self.look_at_game(&game.id).await;
    }

    /// Goes back to the version before the last update. Updates do not come by themselves
    /// any more then: the next one would be the version that was left.
    ///
    /// # Errors
    ///
    /// Refuses with `forbidden`, `game_not_found`, or `game_update_failed` if there is
    /// nothing to go back to.
    pub async fn roll_back_game(&self, user_id: UserId, game_id: String) -> Result<InstalledGame> {
        self.require_admin(user_id)?;
        check_id(&game_id)?;
        let app = self.clone();
        self.finish(async move {
            let game = app.roll_back(&game_id).await?;
            app.tell_games_changed().await?;
            Ok(game)
        })
        .await
    }

    async fn roll_back(&self, game_id: &str) -> Result<InstalledGame> {
        let _change = self.games.change(game_id).await;
        let row = self.game_row(game_id).await?;
        let target = row
            .game
            .previous_version
            .as_ref()
            .and_then(|version| self.games.version(game_id, version));
        let nothing = || {
            refused(
                ErrorCode::GameUpdateFailed,
                "There is no version to return to",
            )
        };
        let target = target.ok_or_else(nothing)?;
        let manifest = stored_manifest(&target.directory)
            .await
            .ok_or_else(nothing)?;

        let name = manifest.name.clone();
        let origin = Origin {
            manifest_url: row.game.manifest_url,
            // An update that is asked for has to see the manifest again.
            etag: None,
            signing_key: row.signing_key,
            previous_version: None,
        };
        let game = self
            .change_row(game_id, move |write, id| {
                library::store_version(write, &manifest, &origin)?;
                write.execute(
                    "UPDATE installed_games SET auto_update = 0 WHERE id = ?1",
                    [id],
                )?;
                Ok(())
            })
            .await?;
        target.forgive();
        self.activate(&game, name, target, None).await;
        Ok(game)
    }

    /// Changes what an admin decides about a game.
    ///
    /// # Errors
    ///
    /// Refuses with `forbidden`, `game_not_found` or `no_fields_to_update`.
    pub async fn change_game(
        &self,
        user_id: UserId,
        game_id: String,
        change: GameChange,
    ) -> Result<InstalledGame> {
        self.require_admin(user_id)?;
        check_id(&game_id)?;
        let is_empty = change.auto_update.is_none()
            && change.enabled_by_default.is_none()
            && change.disabled.is_none()
            && change.optional_permissions.is_none();
        if is_empty {
            return Err(ErrorCode::NoFieldsToUpdate.into());
        }

        let app = self.clone();
        self.finish(async move {
            let is_seen_in_spaces =
                change.enabled_by_default.is_some() || change.disabled.is_some();
            let game = app.apply_change(&game_id, change).await?;
            if is_seen_in_spaces {
                app.tell_games_changed().await?;
            }
            Ok(game)
        })
        .await
    }

    async fn apply_change(&self, game_id: &str, change: GameChange) -> Result<InstalledGame> {
        let _change = self.games.change(game_id).await;
        let old = self.game_row(game_id).await?.game;
        let versions = self.games.versions_of(game_id);

        // This is how an admin tries a game again that kept crashing.
        let is_retry = change.disabled == Some(false)
            && old.disabled
            && old.status == GameStatus::Error
            && !versions.is_empty();
        let disabled = change.disabled;
        let game = self
            .change_row(game_id, move |write, id| {
                write.execute(
                    "UPDATE installed_games SET auto_update = coalesce(?2, auto_update), \
                       enabled_by_default = coalesce(?3, enabled_by_default), disabled = coalesce(?4, disabled), \
                       status = iif(?5, 'installed', status), last_error = iif(?5, NULL, last_error), \
                       updated_at = ?6 WHERE id = ?1",
                    params![
                        id,
                        change.auto_update,
                        change.enabled_by_default,
                        change.disabled,
                        is_retry,
                        clock::now(),
                    ],
                )?;
                library::store_decisions(write, id, &change.optional_permissions.unwrap_or_default())
            })
            .await?;

        if is_retry {
            for version in &versions {
                version.forgive();
            }
        }
        if let Some(is_off) = disabled {
            if let Some(loaded) = self.games.state.lock().games.get_mut(game_id) {
                loaded.is_off = is_off;
            }
            if is_off {
                for version in &versions {
                    self.stop_game(version, false).await;
                }
                self.look_at_game(game_id).await;
            }
        }
        Ok(game)
    }

    /// Removes a game with its files. What people reached in it stays.
    ///
    /// # Errors
    ///
    /// Refuses with `forbidden` or `game_not_found`.
    pub async fn remove_game(&self, user_id: UserId, game_id: String) -> Result<()> {
        self.require_admin(user_id)?;
        check_id(&game_id)?;
        let app = self.clone();
        self.finish(async move {
            let _change = app.games.change(&game_id).await;
            app.game_row(&game_id).await?;
            app.unload(&game_id).await;
            let id = game_id.clone();
            app.store
                .write(move |write| {
                    write.execute("DELETE FROM installed_games WHERE id = ?1", [id])?;
                    Ok::<_, Failure>(())
                })
                .await?;
            app.tell_games_changed().await?;

            remove(app.games.settings.directory.join(&game_id))
                .await
                .map_err(|error| Failure::Broken(format!("files of {game_id}: {error}")))
        })
        .await
    }

    /// Looks for newer versions of every game that updates itself.
    pub async fn update_games(&self) {
        let ids = self
            .store
            .read(|connection| {
                let rows = library::load_all(connection)?;
                Ok::<_, Failure>(
                    rows.into_iter()
                        .map(|row| row.game)
                        .filter(|game| game.auto_update && !game.disabled)
                        .map(|game| (game.id, game.version))
                        .collect::<Vec<_>>(),
                )
            })
            .await
            .unwrap_or_default();

        let mut is_changed = false;
        for (id, version) in ids {
            match self.update(&id, &BTreeSet::new()).await {
                Ok(game) => is_changed |= game.version != version,
                Err(error) => {
                    tracing::warn!(
                        game = id,
                        reason = reason_of(&error),
                        "a game was not updated"
                    );
                }
            }
        }
        if is_changed && let Err(error) = self.tell_games_changed().await {
            tracing::error!(%error, "nobody was told that games were updated");
        }
    }

    /// Finds the games that are installed, after the server started. None of them runs
    /// before somebody plays. A new instance gets its first games.
    ///
    /// # Errors
    ///
    /// Fails if they cannot be read.
    pub async fn start_games(&self) -> Result<()> {
        self.add_default_games().await?;

        let rows = self.store.read(library::load_all).await?;
        for row in rows {
            let _change = self.games.change(&row.game.id).await;
            if self.games.active(&row.game.id).is_none() {
                self.load_game(row).await?;
            }
        }
        Ok(())
    }

    async fn load_game(&self, row: GameRow) -> Result<()> {
        let game = &row.game;
        let Some(active) = self.find_version(&game.id, &game.version, Some(&row)).await else {
            if game.status == GameStatus::Installed {
                let error = format!("Game files for v{} are missing", game.version);
                tracing::error!(game = game.id, error, "a game cannot be played");
                self.change_row(&game.id, move |write, id| {
                    write.execute(
                        "UPDATE installed_games SET status = 'error', last_error = ?2, updated_at = ?3 WHERE id = ?1",
                        params![id, error, clock::now()],
                    )?;
                    Ok(())
                })
                .await?;
            }
            return Ok(());
        };
        let previous = match &game.previous_version {
            Some(version) => self.find_version(&game.id, version, None).await,
            None => None,
        };
        if previous.is_none() && game.previous_version.is_some() {
            self.change_row(&game.id, |write, id| {
                write.execute(
                    "UPDATE installed_games SET previous_version = NULL WHERE id = ?1",
                    [id],
                )?;
                Ok(())
            })
            .await?;
        }

        let kept: Vec<_> = [Some(&active), previous.as_ref()]
            .into_iter()
            .flatten()
            .map(|version| version.directory.clone())
            .collect();
        self.remove_other_versions(&game.id, &kept).await;
        self.games.state.lock().games.insert(
            game.id.clone(),
            Loaded {
                name: game.name.clone(),
                is_off: game.disabled,
                active,
                previous,
                leaving: Vec::new(),
            },
        );
        Ok(())
    }

    /// A version that was brought here earlier. Of one without a manifest, the row says
    /// what is known.
    async fn find_version(
        &self,
        game_id: &str,
        version: &str,
        row: Option<&GameRow>,
    ) -> Option<Arc<Version>> {
        let directory = self.games.directory_of(game_id, version);
        let (files, permissions) = if let Some(manifest) = stored_manifest(&directory).await {
            (files_of(&manifest), manifest.permissions())
        } else {
            let files = Files {
                server: "server.mjs".to_owned(),
                icon: row?.icon.clone(),
                cover: row?.cover.clone(),
                simulation: None,
            };
            (files, Permission::LEGACY.into())
        };
        let version = Version::new(
            game_id.to_owned(),
            version.to_owned(),
            directory,
            files,
            permissions,
        );
        is_file(version.file(None, &version.files.server))
            .await
            .then_some(version)
    }

    /// Versions that were still played, or half here, when the server stopped.
    async fn remove_other_versions(&self, game_id: &str, kept: &[PathBuf]) {
        let Ok(mut entries) = fs::read_dir(self.games.settings.directory.join(game_id)).await
        else {
            return;
        };
        while let Ok(Some(entry)) = entries.next_entry().await {
            let path = entry.path();
            if !kept.contains(&path)
                && let Err(error) = remove(path).await
            {
                tracing::warn!(game = game_id, %error, "an old version is still there");
            }
        }
    }

    async fn add_default_games(&self) -> Result<()> {
        let settings = &self.games.settings;
        let defaults = [
            DefaultGame {
                id: "juno",
                name: "Juno",
                bit: 1,
                manifest_url: settings.juno.as_deref(),
            },
            DefaultGame {
                id: "jolf",
                name: "JOLF",
                bit: 2,
                manifest_url: settings.jolf.as_deref(),
            },
        ];
        for game in defaults {
            let Some(url) = game.manifest_url else {
                continue;
            };
            let (id, address) = (game.id, url.to_owned());
            let is_new = self
                .store
                .write(move |write| {
                    let changed = write.execute(
                        "UPDATE instance_settings SET default_games_seeded = default_games_seeded | ?1, \
                           updated_at = ?2 WHERE default_games_seeded & ?1 = 0",
                        (game.bit, clock::now()),
                    )?;
                    let is_here = library::load(write, id)?.is_some()
                        || library::load_id_at(write, &address)?.is_some();
                    Ok::<_, Failure>(changed == 1 && !is_here)
                })
                .await?;
            if !is_new {
                continue;
            }

            let request = InstallRequest {
                manifest_url: url.to_owned(),
                manifest_hash: None,
                optional_permissions: Decisions::new(),
            };
            match self.install(request).await {
                Ok(_) => self.tell_games_changed().await?,
                Err(error) => {
                    let reason = reason_of(&error);
                    tracing::warn!(
                        game = id,
                        reason,
                        "a game new instances have was not installed"
                    );
                    self.store_missing(&game, url, reason).await?;
                }
            }
        }
        Ok(())
    }

    /// A default game could not be installed. An admin sees it, and can try again.
    async fn store_missing(&self, game: &DefaultGame<'_>, url: &str, error: String) -> Result<()> {
        let (id, name, url) = (game.id, game.name, url.to_owned());
        self.store
            .write(move |write| {
                write.execute(
                    "INSERT INTO installed_games (id, manifest_url, name, version, min_players, max_players, \
                       status, last_error, installed_at, updated_at, last_checked_at) \
                     VALUES (?1, ?2, ?3, '0.0.0', 2, 6, 'error', ?4, ?5, ?5, ?5) ON CONFLICT DO NOTHING",
                    params![id, url, name, error, clock::now()],
                )?;
                Ok(())
            })
            .await
    }

    /// Takes a game out of the ones that can run.
    async fn unload(&self, game_id: &str) {
        let versions = self.games.versions_of(game_id);
        self.games.state.lock().games.remove(game_id);
        for version in versions {
            self.stop_game(&version, true).await;
        }
    }

    async fn game_row(&self, game_id: &str) -> Result<GameRow> {
        let id = game_id.to_owned();
        self.store
            .read(move |connection| {
                library::load(connection, &id)?.ok_or_else(|| ErrorCode::GameNotFound.into())
            })
            .await
    }

    /// Changes what is stored about a game, and returns all of it.
    async fn change_row(
        &self,
        game_id: &str,
        change: impl FnOnce(&Write<'_>, &str) -> Result<()> + Send + 'static,
    ) -> Result<InstalledGame> {
        let id = game_id.to_owned();
        self.store
            .write(move |write| {
                change(write, &id)?;
                let row = library::load(write, &id)?.ok_or(ErrorCode::GameNotFound)?;
                Ok(row.game)
            })
            .await
    }

    async fn nothing_new(&self, game_id: &str, etag: Option<String>) -> Result<InstalledGame> {
        self.change_row(game_id, move |write, id| {
            write.execute(
                "UPDATE installed_games SET manifest_etag = ?2, pending_update_json = NULL, last_checked_at = ?3 \
                 WHERE id = ?1",
                params![id, etag, clock::now()],
            )?;
            Ok(())
        })
        .await
    }

    /// Writes down why there is no update. The version that is here goes on.
    async fn update_failed(&self, game_id: &str, reason: String) -> Failure {
        let error = reason.clone();
        let stored = self
            .change_row(game_id, move |write, id| {
                write.execute(
                    "UPDATE installed_games SET last_error = ?2, last_checked_at = ?3 WHERE id = ?1",
                    params![id, error, clock::now()],
                )?;
                Ok(())
            })
            .await;
        match stored {
            Ok(_) => refused(ErrorCode::GameUpdateFailed, reason),
            Err(error) => error,
        }
    }

    async fn find_manifest(&self, url: &str) -> Result<Found> {
        let invalid = |reason: String| refused(ErrorCode::GameManifestInvalid, reason);
        self.fetch_manifest(url, None)
            .await
            .map_err(invalid)?
            .ok_or_else(|| invalid("The manifest was not sent".to_owned()))
    }

    /// The manifest at an address, or `None` if it is still the `known` one.
    async fn fetch_manifest(
        &self,
        url: &str,
        known: Option<&str>,
    ) -> Result<Option<Found>, String> {
        if !is_web_address(url) {
            return Err("The address of a manifest must be http or https".to_owned());
        }
        let wish = Wish {
            accept: Some("application/json"),
            known,
            ..Wish::default()
        };
        let fetch = async {
            let answer = self
                .games
                .outbound
                .get(url, wish)
                .await
                .map_err(|error| error.to_string())?;
            if known.is_some() && answer.status() == NOT_MODIFIED {
                return Ok(None);
            }
            if !answer.is_success() {
                return Err(format!(
                    "The manifest cannot be read (HTTP {})",
                    answer.status()
                ));
            }
            let etag = answer.mark().map(str::to_owned);
            let text = answer
                .body(MAX_MANIFEST)
                .await
                .ok_or("The manifest is too long or breaks off")?;
            Ok(Some((etag, text)))
        };
        let Some((etag, text)) = timeout(MANIFEST_TIME, fetch)
            .await
            .map_err(|_| "The manifest takes too long")??
        else {
            return Ok(None);
        };

        let manifest = Manifest::parse(&text).map_err(|error| error.to_string())?;
        Ok(Some(Found {
            signing_key: manifest.signing_key().map_err(|error| error.to_string())?,
            etag,
            hash: to_hex(&Sha256::digest(&text)),
            manifest,
        }))
    }

    /// Fetches a version, checks that it is what the manifest says, and tries whether it
    /// starts. The error is a text for admins. Nothing is left behind then.
    async fn bring(&self, manifest: &Manifest) -> Result<Arc<Version>, String> {
        let bundle = self.fetch_bundle(manifest).await?;
        let directory = self.games.directory_of(&manifest.id, &manifest.version);
        let (target, expected) = (directory.clone(), manifest.bundle.sha256.clone());
        task::spawn_blocking(move || {
            if to_hex(&Sha256::digest(&bundle)) != expected {
                return Err("The package is not the one of the manifest (SHA-256)".to_owned());
            }
            archive::unpack(&bundle, &target).map_err(|error| error.to_string())
        })
        .await
        .map_err(|error| error.to_string())??;

        let version = Version::new(
            manifest.id.clone(),
            manifest.version.clone(),
            directory.clone(),
            files_of(manifest),
            manifest.permissions(),
        );
        let tried = self.try_version(manifest, &version).await;
        if tried.is_err() {
            // It is tried again from the start in any case.
            let _ = remove(directory).await;
        }
        tried.map(|()| version)
    }

    async fn try_version(&self, manifest: &Manifest, version: &Arc<Version>) -> Result<(), String> {
        let Entry {
            server,
            client,
            simulation,
            ..
        } = &manifest.entry;
        for path in [server, client].into_iter().chain(simulation) {
            if !is_file(version.file(None, path)).await {
                return Err(format!("The package has no {path}"));
            }
        }
        fs::write(
            version.directory.join(STORED_MANIFEST),
            library::text_of(manifest),
        )
        .await
        .map_err(|error| error.to_string())?;

        let instance = self.launch_game(version).await?;
        instance.stop().await;
        Ok(())
    }

    async fn fetch_bundle(&self, manifest: &Manifest) -> Result<Vec<u8>, String> {
        let size =
            usize::try_from(manifest.bundle.size_bytes).map_err(|error| error.to_string())?;
        let fetch = async {
            let answer = self
                .games
                .outbound
                .get(&manifest.bundle.url, Wish::default())
                .await
                .map_err(|error| error.to_string())?;
            if !answer.is_success() {
                return Err(format!(
                    "The package cannot be read (HTTP {})",
                    answer.status()
                ));
            }
            answer
                .body(size)
                .await
                .filter(|bundle| bundle.len() == size)
                .ok_or_else(|| "The package does not have the size of the manifest".to_owned())
        };
        timeout(BUNDLE_TIME, fetch)
            .await
            .map_err(|_| "The package takes too long")?
    }

    async fn has_same_files(&self, version: &Version, manifest: &Manifest) -> bool {
        stored_manifest(&version.directory)
            .await
            .is_some_and(|stored| stored.bundle.sha256 == manifest.bundle.sha256)
    }

    /// A file of the pages of a version, if there can be one at this path.
    #[must_use]
    pub fn game_asset(&self, game_id: &str, version: &str, path: &str) -> Option<PathBuf> {
        self.games.version(game_id, version)?.file(Some(WEB), path)
    }

    /// The icon of a game.
    #[must_use]
    pub fn game_icon(&self, game_id: &str) -> Option<PathBuf> {
        let version = self.games.active(game_id)?;
        version.file(None, version.files.icon.as_deref()?)
    }

    /// The large picture of a game.
    #[must_use]
    pub fn game_cover(&self, game_id: &str) -> Option<PathBuf> {
        let version = self.games.active(game_id)?;
        version.file(None, version.files.cover.as_deref()?)
    }
}
