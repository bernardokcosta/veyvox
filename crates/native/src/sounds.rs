//! Sounds of spaces: read from any file somebody chose, and kept on the disk so that calls
//! can play them and nobody loads them twice.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

use tokio::sync::Semaphore;
use veyvox_client::files::Outbound;

use crate::attachments::{content, done, remove};

const FOLDER: &str = "sounds";
/// A sound that was not played for so long is loaded again when it is.
const KEPT_FOR: Duration = Duration::from_hours(24 * 30);
/// The most samples of a file, over all its channels, which takes 200 MB.
const MOST_SAMPLES: usize = 50_000_000;

/// The sounds that are on the disk.
#[derive(Clone, Debug)]
pub struct Sounds {
    folder: Arc<Path>,
    /// One is unpacked at a time, because each can take a lot of memory.
    turn: Arc<Semaphore>,
}

impl Sounds {
    /// Below this folder. What nobody played for long is removed.
    ///
    /// # Errors
    ///
    /// The disk refuses.
    pub fn open(folder: &Path) -> io::Result<Self> {
        let folder = folder.join(FOLDER);
        fs::create_dir_all(&folder)?;
        for file in fs::read_dir(&folder)?.flatten() {
            let changed = file.metadata().and_then(|about| about.modified());
            let age = changed.map(|at| SystemTime::now().duration_since(at).unwrap_or_default());
            if age.is_ok_and(|age| age > KEPT_FOR) {
                remove(&file.path());
            }
        }
        Ok(Self {
            folder: folder.into(),
            turn: Arc::new(Semaphore::new(1)),
        })
    }

    /// Every sample of a file, with one channel. `None` if it is no sound or too long.
    pub async fn read(&self, file: Outbound) -> Option<Vec<f32>> {
        // Nobody closes it.
        let _turn = self.turn.acquire().await.ok()?;
        done(move || {
            let file = content(&file)?;
            veyvox_audio::file::read(file, MOST_SAMPLES).map_err(io::Error::other)
        })
        .await
    }

    /// Where a sound is that was kept, if it still is.
    pub async fn kept(&self, name: &str) -> Option<String> {
        let path = self.path(name)?;
        done(move || {
            if !path.is_file() {
                return Ok(None);
            }
            // It counts from the last time somebody heard it.
            let touched = fs::File::options()
                .append(true)
                .open(&path)
                .and_then(|file| file.set_modified(SystemTime::now()));
            if let Err(error) = touched {
                tracing::debug!(%error, "a sound looks older than it is");
            }
            Ok(written(&path))
        })
        .await?
    }

    /// Keeps a sound, and says where. It is there as a whole or not at all.
    pub async fn keep(&self, name: &str, file: Vec<u8>) -> Option<String> {
        let path = self.path(name)?;
        done(move || {
            let folder = path.parent().unwrap_or(Path::new("."));
            let mut new = tempfile::NamedTempFile::new_in(folder)?;
            io::Write::write_all(&mut new, &file)?;
            new.persist(&path)?;
            Ok(written(&path))
        })
        .await?
    }

    /// Nothing for a name that would lead out of the folder.
    fn path(&self, name: &str) -> Option<PathBuf> {
        let is_plain = !name.is_empty()
            && !name.starts_with('.')
            && name
                .chars()
                .all(|it| it.is_ascii_alphanumeric() || "-_.".contains(it));
        is_plain.then(|| self.folder.join(format!("{name}.wav")))
    }
}

/// As text for the program that plays it.
fn written(path: &Path) -> Option<String> {
    path.to_str().map(ToOwned::to_owned)
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;
    use veyvox_client::files::Content;

    use super::*;

    #[tokio::test]
    async fn a_sound_is_there_until_nobody_plays_it_for_long() {
        let folder = TempDir::new().unwrap();
        let sounds = Sounds::open(folder.path()).unwrap();
        assert_eq!(sounds.kept("sound-1").await, None);

        let path = sounds.keep("sound-1", vec![1, 2]).await.unwrap();
        assert_eq!(fs::read(&path).unwrap(), [1, 2]);
        assert_eq!(sounds.kept("sound-1").await, Some(path.clone()));

        let long_ago = SystemTime::now() - KEPT_FOR - Duration::from_secs(1);
        let file = fs::File::options().append(true).open(&path).unwrap();
        file.set_modified(long_ago).unwrap();
        drop(file);
        let sounds = Sounds::open(folder.path()).unwrap();
        assert_eq!(sounds.kept("sound-1").await, None);
    }

    #[tokio::test]
    async fn a_name_never_leads_out_of_the_folder() {
        let folder = TempDir::new().unwrap();
        let sounds = Sounds::open(folder.path()).unwrap();
        for name in ["", "../up", "a/b", "a\\b", "c:x", ".."] {
            assert_eq!(sounds.keep(name, vec![1]).await, None, "{name}");
        }
    }

    #[tokio::test]
    async fn what_is_no_sound_is_not_read() {
        let folder = TempDir::new().unwrap();
        let sounds = Sounds::open(folder.path()).unwrap();
        let file = Outbound {
            name: "notes.mp3".to_owned(),
            size: 5,
            content: Content::Bytes(b"notes".as_slice().into()),
        };
        assert!(sounds.read(file).await.is_none());
    }
}
