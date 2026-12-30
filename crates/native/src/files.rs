//! Small texts on the disk, one file each.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    thread,
};

use anyhow::Context;
use serde::de::IgnoredAny;

/// More than this are not waiting to be written. Whoever waiting more waits.
const WAITING: usize = 64;

/// The folder of this app. Writing happens in the background, one after the other.
#[derive(Debug, Clone)]
pub struct Files {
    folder: Arc<Path>,
    writer: mpsc::SyncSender<Write>,
}

#[derive(Debug)]
enum Write {
    Text {
        path: PathBuf,
        text: String,
    },
    /// Somebody wants to know that everything before was written.
    Done(mpsc::SyncSender<()>),
}

impl Files {
    /// Opens a folder, and makes it first if it is not there.
    ///
    /// # Errors
    ///
    /// If the folder cannot be used.
    pub fn open(folder: &Path) -> anyhow::Result<Self> {
        fs::create_dir_all(folder)
            .with_context(|| format!("cannot use the folder {}", folder.display()))?;

        let (writer, waiting) = mpsc::sync_channel(WAITING);
        thread::Builder::new()
            .name("files".to_owned())
            .spawn(move || {
                for write in waiting {
                    match write {
                        Write::Text { path, text } => {
                            if let Err(error) = replace(&path, &text) {
                                tracing::error!(%error, path = %path.display(), "cannot keep it");
                            }
                        }
                        Write::Done(done) => drop(done.send(())),
                    }
                }
            })?;
        Ok(Self {
            folder: folder.into(),
            writer,
        })
    }

    /// Where everything is.
    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// What was kept under a name.
    pub fn read(&self, name: &str) -> Option<String> {
        let path = self.path(name);
        match fs::read_to_string(&path) {
            Ok(text) if serde_json::from_str::<IgnoredAny>(&text).is_ok() => Some(text),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) if error.kind() != io::ErrorKind::InvalidData => {
                tracing::error!(%error, name, "cannot read what was kept");
                None
            }
            Ok(_) | Err(_) => {
                put_aside(&path);
                None
            }
        }
    }

    /// Keeps a text, soon.
    pub fn write(&self, name: &str, text: String) {
        let path = self.path(name);
        if self.writer.send(Write::Text { path, text }).is_err() {
            tracing::error!(name, "nobody waiting any more");
        }
    }

    /// Waits until everything is on the disk.
    pub fn finish(&self) {
        let (done, wait) = mpsc::sync_channel(1);
        if self.writer.send(Write::Done(done)).is_ok() {
            // Nobody answers if the thread is gone, and then there is nothing to wait for.
            let _: Result<(), mpsc::RecvError> = wait.recv();
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.join(format!("{name}.json"))
    }
}

/// Keeps a file that is damaged under another name: somebody may want what is left of it, and
/// the app makes a new one.
fn put_aside(path: &Path) {
    let moved = fs::rename(path, path.with_extension("json.damaged"));
    tracing::error!(path = %path.display(), ?moved, "a file is damaged, and was put aside");
}

/// Never leaves half a file, whatever happens in between.
fn replace(path: &Path, text: &str) -> io::Result<()> {
    let new = path.with_extension("json.new");
    let mut file = fs::File::create(&new)?;
    io::Write::write_all(&mut file, text.as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::rename(new, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_file_is_put_aside_and_not_lost() {
        let folder = tempfile::tempdir().unwrap();
        let files = Files::open(folder.path()).unwrap();
        let path = folder.path().join("settings.json");
        let aside = folder.path().join("settings.json.damaged");

        for damaged in [&b"{\"language\":"[..], b"\0\0\0\0", b"\"\xff\""] {
            fs::write(&path, damaged).unwrap();
            assert_eq!(files.read("settings"), None);
            assert!(!path.exists());
            assert_eq!(fs::read(&aside).unwrap(), damaged);
        }
    }

    #[test]
    fn what_is_kept_is_there_next_time() {
        let folder = tempfile::tempdir().unwrap();
        let open = || Files::open(folder.path()).unwrap();

        let files = open();
        assert_eq!(files.read("settings"), None);
        files.write("settings", "1".to_owned());
        files.write("settings", "2".to_owned());
        files.finish();

        assert_eq!(open().read("settings").as_deref(), Some("2"));
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
    }
}
