//! Pictures that many people use: stickers and icons of games. Each is stored once,
//! under the hash of its content, for as long as something shows it.

use std::path::{Path, PathBuf};

use sha2::{Digest as _, Sha256};
use tokio::{fs, io, sync::RwLock};
pub use veyvox_domain::stickers::AssetId;

use crate::{App, Failure, Result, clock};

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
        self.directory.join(format!("{}.webp", id.as_str()))
    }

    /// Where its small version is.
    pub(crate) fn preview_path(&self, id: &AssetId) -> PathBuf {
        self.directory.join(format!("{}_preview.webp", id.as_str()))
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
        let id = AssetId::new(Sha256::digest(&picture).into());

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
