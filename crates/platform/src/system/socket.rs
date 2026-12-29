//! A file that only one program can lock, and a socket next to it.

use std::{
    fs::{self, DirBuilder, File, OpenOptions, TryLockError},
    hash::{DefaultHasher, Hash, Hasher},
    io,
    os::unix::fs::{DirBuilderExt as _, MetadataExt as _},
    path::PathBuf,
};

use tokio::net::{UnixListener, UnixStream};

pub(crate) struct Door {
    listener: UnixListener,
    socket: PathBuf,
    /// Locked for as long as this lives. The system unlocks it whatever happens to the app.
    _lock: File,
}

impl Door {
    /// `None` if another app has it.
    pub(crate) fn open(key: &str) -> io::Result<Option<Self>> {
        let place = place(key)?;
        let lock = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(place.with_extension("lock"))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Error(error)) => return Err(error),
        }

        let socket = place.with_extension("sock");
        // One that did not end well left it.
        if let Err(error) = fs::remove_file(&socket)
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(error);
        }
        let listener = UnixListener::bind(&socket)?;
        Ok(Some(Self {
            listener,
            socket,
            _lock: lock,
        }))
    }

    pub(crate) async fn next(&mut self) -> io::Result<UnixStream> {
        self.listener.accept().await.map(|(visitor, _)| visitor)
    }

    pub(crate) async fn knock(key: &str) -> io::Result<UnixStream> {
        UnixStream::connect(place(key)?.with_extension("sock")).await
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        // The next one would remove it as well.
        let _ = fs::remove_file(&self.socket);
    }
}

/// Where the files are, in a folder that nobody else can use. The path of a socket is
/// short, so the key is not in it as it is.
fn place(key: &str) -> io::Result<PathBuf> {
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    let user = rustix::process::getuid().as_raw();
    let base = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
    let folder = base.join(format!("veyvox-{user}"));
    match DirBuilder::new().mode(0o700).create(&folder) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error),
        _ => {}
    }
    // In a folder for everybody somebody else could have made it.
    let about = fs::symlink_metadata(&folder)?;
    if !about.is_dir() || about.uid() != user || about.mode() & 0o077 != 0 {
        return Err(io::Error::other("the folder for the socket is not safe"));
    }
    Ok(folder.join(format!("{:016x}", hasher.finish())))
}
