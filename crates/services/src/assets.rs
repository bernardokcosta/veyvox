//! Pictures that many people use: stickers and icons of games. Each is stored once,
//! under the hash of its content, for as long as something shows it.

use std::path::{Path, PathBuf};

use serde::Serialize;
use sha2::{Digest as _, Sha256};
use tokio::{fs, io, sync::RwLock};
use veyvox_store::rusqlite::{
    self, ToSql,
    types::{Assign, FromSql, FromSqlError, FromSqlResult, ValueRef},
};

use crate::{App, Failure, Result, accounts::tokens::to_hex, clock};

/// A SHA-256 in hexadecimal.
const ID_LENGTH: usize = 64;

/// Which picture. Safe as a part of a file name.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct AssetId(String);

impl AssetId {
    fn of(content: &[u8]) -> Self {
        Self(to_hex(&Sha256::digest(content)))
    }

    /// The id as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The text is no id of a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("not the id of a picture")]
pub struct NoAssetId;

impl std::str::FromStr for AssetId {
    type Err = NoAssetId;

    fn from_str(text: &str) -> Result<Self, NoAssetId> {
        let is_id = text.len() == ID_LENGTH
            && text
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
        is_id.then(|| Self(text.to_owned())).ok_or(NoAssetId)
    }
}

impl ToSql for AssetId {
    fn to_sql(&self, target: Assign<'_>) -> rusqlite::Result<()> {
        self.0.to_sql(target)
    }
}

impl FromSql for AssetId {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        value.as_str()?.parse().map_err(FromSqlError::other)
    }
}

/// A directory of such pictures, with a table that says which there are.
pub(crate) struct Assets {
    pub(crate) directory: PathBuf,
    pub(crate) table: &'static str,
    /// Whoever adds one shares this, and whoever takes unused ones away has it alone.
    /// Otherwise a picture could go away between its row and its file.
    pub(crate) turn: RwLock<()>,
}

impl Assets {
    pub(crate) fn new(directory: PathBuf, table: &'static str) -> Self {
        Self {
            directory,
            table,
            turn: RwLock::default(),
        }
    }

    /// Where a picture is.
    pub(crate) fn path(&self, id: &AssetId) -> PathBuf {
        self.directory.join(format!("{}.webp", id.0))
    }

    /// Where its small version is.
    pub(crate) fn preview_path(&self, id: &AssetId) -> PathBuf {
        self.directory.join(format!("{}_preview.webp", id.0))
    }

    /// Writes a file so that nobody ever sees half of it.
    pub(crate) async fn write(&self, path: &Path, content: &[u8]) -> io::Result<()> {
        fs::create_dir_all(&self.directory).await?;
        let unfinished = path.with_extension(format!("{:016x}.tmp", rand::random::<u64>()));

        let written = async {
            fs::write(&unfinished, content).await?;
            fs::rename(&unfinished, path).await
        };
        let written = written.await;
        if written.is_err() {
            let _ = fs::remove_file(&unfinished).await;
        }
        written
    }
}

impl App {
    /// Stores a picture and its small version. Until something uses it, it stays for
    /// as long as unused ones may.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be written.
    pub(crate) async fn keep_asset(
        &self,
        assets: &Assets,
        picture: Vec<u8>,
        preview: Option<Vec<u8>>,
    ) -> Result<AssetId> {
        let _turn = assets.turn.read().await;
        let id = AssetId::of(&picture);

        // The row first: a file without one is taken for a leftover.
        let (table, row) = (assets.table, id.clone());
        self.store
            .write(move |write| {
                write.execute(
                    &format!(
                        "INSERT INTO {table} (id, created_at) VALUES (?1, ?2) \
                         ON CONFLICT (id) DO UPDATE SET created_at = excluded.created_at"
                    ),
                    (row, clock::now()),
                )?;
                Ok::<_, Failure>(())
            })
            .await?;

        if let Some(preview) = preview {
            assets
                .write(&assets.preview_path(&id), &preview)
                .await
                .map_err(broken)?;
        }
        assets
            .write(&assets.path(&id), &picture)
            .await
            .map_err(broken)?;
        Ok(id)
    }

    /// Whether there is such a picture.
    pub(crate) async fn has_asset(&self, assets: &Assets, id: &AssetId) -> Result<bool> {
        let (table, row) = (assets.table, id.clone());
        let is_known: bool = self
            .store
            .read(move |connection| {
                connection
                    .prepare_cached(&format!(
                        "SELECT EXISTS (SELECT 1 FROM {table} WHERE id = ?1)"
                    ))?
                    .query_row([row], |row| row.get(0))
                    .map_err(Failure::from)
            })
            .await?;
        Ok(is_known && fs::try_exists(assets.path(id)).await.map_err(broken)?)
    }
}

#[expect(clippy::needless_pass_by_value, reason = "map_err passes it so")]
fn broken(error: io::Error) -> Failure {
    Failure::Broken(format!("a picture cannot be stored: {error}"))
}
