//! Where uploads are until they are whole.

use std::{
    collections::HashMap,
    fmt, io,
    path::{Path, PathBuf},
    str::FromStr,
    time::UNIX_EPOCH,
};

use serde::{Deserialize, Serialize};
use tokio::fs::{self, File, OpenOptions};
use veyvox_domain::ids::UserId;

use super::broken;
use crate::{Failure, Result, accounts::tokens::to_hex};

const ID_BYTES: usize = 16;
const TICKET: &str = "json";

/// Names an upload. Nobody can guess one.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct UploadId(String);

impl UploadId {
    pub(super) fn random() -> Self {
        Self(to_hex(&rand::random::<[u8; ID_BYTES]>()))
    }
}

impl fmt::Display for UploadId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// The text is not the name of an upload.
#[derive(Debug, thiserror::Error)]
#[error("not an upload")]
pub struct NotAnUpload;

impl FromStr for UploadId {
    type Err = NotAnUpload;

    fn from_str(text: &str) -> Result<Self, NotAnUpload> {
        let is_id = text.len() == ID_BYTES * 2
            && text
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
        is_id.then(|| Self(text.to_owned())).ok_or(NotAnUpload)
    }
}

/// What was announced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Ticket {
    pub(super) user_id: UserId,
    pub(super) length: u64,
    pub(super) name: String,
    pub(super) metadata: String,
    pub(super) created_at: i64,
}

/// What there is of an upload that is not whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unfinished {
    /// Which one. `None` for files that are not one.
    pub(super) id: Option<UploadId>,
    /// When it began, if that can be read.
    pub(super) created_at: Option<i64>,
    pub(super) files: Vec<PathBuf>,
    /// When something last arrived, in milliseconds since 1970.
    pub modified_at: i64,
    /// How large its files are together.
    pub size: u64,
}

/// The directory of uploads that are not whole.
#[derive(Debug, Clone)]
pub(crate) struct Staging(PathBuf);

impl Staging {
    pub(crate) const fn new(directory: PathBuf) -> Self {
        Self(directory)
    }

    /// Where the bytes of an upload are.
    pub(super) fn path(&self, id: &UploadId) -> PathBuf {
        self.0.join(&id.0)
    }

    fn ticket_path(&self, id: &UploadId) -> PathBuf {
        self.path(id).with_extension(TICKET)
    }

    pub(super) async fn create(&self, id: &UploadId, ticket: &Ticket) -> Result<()> {
        let text = serde_json::to_vec(ticket)
            .map_err(|error| Failure::Broken(format!("an upload cannot be noted: {error}")))?;

        fs::create_dir_all(&self.0).await.map_err(broken)?;
        File::create(self.path(id)).await.map_err(broken)?;
        fs::write(self.ticket_path(id), text).await.map_err(broken)
    }

    pub(super) async fn ticket(&self, id: &UploadId) -> Result<Option<Ticket>> {
        match fs::read(self.ticket_path(id)).await {
            Ok(text) => Ok(serde_json::from_slice(&text).ok()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(broken(error)),
        }
    }

    pub(super) async fn length(&self, id: &UploadId) -> Result<u64> {
        let metadata = fs::metadata(self.path(id)).await.map_err(broken)?;
        Ok(metadata.len())
    }

    pub(super) async fn append(&self, id: &UploadId) -> Result<File> {
        OpenOptions::new()
            .append(true)
            .open(self.path(id))
            .await
            .map_err(broken)
    }

    /// Deletes all there is of an upload.
    pub(super) async fn remove(&self, id: &UploadId) {
        self.remove_files(&[self.ticket_path(id), self.path(id)])
            .await;
    }

    pub(super) async fn remove_files(&self, files: &[PathBuf]) {
        for file in files {
            match fs::remove_file(file).await {
                Err(error) if error.kind() != io::ErrorKind::NotFound => {
                    tracing::warn!(%error, "an unfinished upload cannot be deleted");
                }
                Ok(()) | Err(_) => {}
            }
        }
    }

    /// Everything that is here.
    pub(crate) async fn list(&self) -> Result<Vec<Unfinished>> {
        let mut entries = match fs::read_dir(&self.0).await {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(broken(error)),
        };

        let mut uploads: HashMap<String, Unfinished> = HashMap::new();
        while let Some(entry) = entries.next_entry().await.map_err(broken)? {
            let (path, Ok(metadata)) = (entry.path(), entry.metadata().await) else {
                continue;
            };
            if !metadata.is_file() {
                continue;
            }
            let stem = stem(&path);
            let modified_at = metadata
                .modified()
                .ok()
                .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
                .and_then(|at| i64::try_from(at.as_millis()).ok())
                .unwrap_or_default();

            let upload = uploads.entry(stem.clone()).or_insert_with(|| Unfinished {
                id: stem.parse().ok(),
                created_at: None,
                files: Vec::new(),
                modified_at,
                size: 0,
            });
            upload.files.push(path);
            upload.modified_at = upload.modified_at.max(modified_at);
            upload.size += metadata.len();
        }

        for upload in uploads.values_mut() {
            if let Some(id) = &upload.id {
                upload.created_at = self.ticket(id).await?.map(|ticket| ticket.created_at);
            }
        }
        Ok(uploads.into_values().collect())
    }
}

/// The name up to the first dot: all files of an upload begin with its id.
fn stem(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    name.split('.').next().unwrap_or_default().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_is_what_was_made_as_one_and_no_path() {
        let id = UploadId::random();

        assert_eq!(id.to_string().parse::<UploadId>().unwrap(), id);
        for text in ["", "../../etc/passwd", "0123456789abcdef", &"G".repeat(32)] {
            assert!(text.parse::<UploadId>().is_err(), "{text}");
        }
    }
}
