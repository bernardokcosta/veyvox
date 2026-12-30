//! Sockets, which are files in a folder.

use std::{
    env,
    fs::{self, Permissions},
    io,
    os::unix::fs::{FileTypeExt, PermissionsExt},
    path::{Path, PathBuf},
    time::Duration,
};

use tokio::{
    net::{UnixListener, UnixStream},
    time::timeout,
};

/// How long to wait for a program to answer that has a socket. One that takes longer is
/// busy, not gone.
const PATIENCE: Duration = Duration::from_millis(400);

/// The path of a socket.
pub(crate) type Place = PathBuf;

pub(super) fn places(name: &str) -> Vec<Place> {
    let filled = |name| env::var_os(name).filter(|folder| !folder.is_empty());
    let own = filled("XDG_RUNTIME_DIR");
    let shared = ["TMPDIR", "TMP", "TEMP"].into_iter().find_map(filled);

    places_in(
        own.map(PathBuf::from),
        shared.map_or("/tmp".into(), PathBuf::from),
        name,
    )
}

/// Programs look in the folder of the person first, then in the one for everybody.
fn places_in(own: Option<PathBuf>, shared: PathBuf, name: &str) -> Vec<Place> {
    let own = own.filter(|own| *own != shared);
    let folders = own.into_iter().chain([shared]);

    folders
        .flat_map(|folder| {
            (0..super::NAMES).map(move |number| folder.join(format!("{name}-{number}")))
        })
        .collect()
}

/// A socket, which is deleted with this.
pub(super) struct Listener {
    path: Place,
    socket: UnixListener,
}

impl Listener {
    /// Nothing if another program has the name.
    pub(super) async fn open(path: Place) -> Option<Self> {
        if !is_free(&path).await {
            return None;
        }

        let socket = UnixListener::bind(&path).ok()?;
        // Others on this computer have nothing to tell. The folder keeps most out already.
        if let Err(error) = fs::set_permissions(&path, Permissions::from_mode(0o600)) {
            tracing::debug!(%error, "a socket is open to others");
        }

        Some(Self { path, socket })
    }

    pub(super) async fn next(&mut self) -> io::Result<UnixStream> {
        Ok(self.socket.accept().await?.0)
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// Whether nobody listens at a path. A socket that a crashed program left is deleted;
/// anything else that is there is not ours to touch.
async fn is_free(path: &Path) -> bool {
    let Ok(there) = fs::symlink_metadata(path) else {
        return true;
    };
    if !there.file_type().is_socket() {
        return false;
    }

    let answer = timeout(PATIENCE, UnixStream::connect(path)).await;
    let is_left =
        matches!(answer, Ok(Err(error)) if error.kind() == io::ErrorKind::ConnectionRefused);
    is_left && fs::remove_file(path).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_folders_have_all_names() {
        let places = places_in(Some("/run/user/1".into()), "/tmp".into(), "x");
        assert_eq!(places.len(), 20);
        assert_eq!(places[0], Path::new("/run/user/1/x-0"));
        assert_eq!(places[19], Path::new("/tmp/x-9"));

        assert_eq!(places_in(Some("/tmp".into()), "/tmp".into(), "x").len(), 10);
        assert_eq!(places_in(None, "/tmp".into(), "x").len(), 10);
    }

    #[tokio::test]
    async fn only_free_names_are_taken() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = |name: &str| folder.path().join(name);
        let taken = UnixListener::bind(path("taken")).expect("a socket");
        drop(UnixListener::bind(path("left")).expect("a socket"));
        fs::write(path("file"), "important").expect("written");

        assert!(Listener::open(path("taken")).await.is_none());
        assert!(Listener::open(path("file")).await.is_none());
        assert!(path("file").exists());
        let left = Listener::open(path("left")).await.expect("free by now");
        let free = Listener::open(path("free")).await.expect("free");

        let mode = fs::metadata(path("free"))
            .expect("a socket")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        drop((left, free));
        assert!(!path("free").exists() && !path("left").exists());
        assert!(path("taken").exists());
        drop(taken);
    }
}
