//! Where the engine for pages is on this computer, and how it gets there.
//!
//! The app comes with a small program for it. What makes it large, Chromium, is loaded when
//! somebody opens a game or a player for the first time, and stays for as long as the app
//! uses the same version of it.

use std::{
    ffi::OsStr,
    fs::{self, File},
    io::{self, BufReader},
    path::{Path, PathBuf},
    sync::Arc,
};

use directories::ProjectDirs;
use lzma_rust2::XzReader;
use tokio::{sync::watch, task::spawn_blocking};
use veyvox_link::process::Program;
use veyvox_platform::identity::{ID, NAME};
use veyvox_ui::{EngineState, Missing};
use veyvox_update::ENGINE;

use crate::{
    programs::with_settings,
    update::{EngineSource, Trouble},
};

/// What the program is called, and the setting that says where it is instead, with all of
/// Chromium.
const PROGRAM: &str = "veyvox-embed";
const LOCATION: &str = "VEYVOX_EMBED_PROGRAM";
/// Its place among the things of the app.
const FOLDER: &str = "engine";
/// Where it is while it is loading, and what it needs only while it runs.
const LOADING: &str = "loading";
const RUNNING: &str = "running";

/// Finds the engine, or brings it here.
#[derive(Debug, Clone)]
pub(crate) struct Shelf {
    /// `None` if this account has no place for it.
    folder: Option<Arc<Path>>,
    source: EngineSource,
}

impl Shelf {
    /// The usual place, or one in the folder that is used instead of the usual ones.
    pub(crate) fn new(folder: Option<&OsStr>) -> Self {
        let folder = match folder {
            Some(folder) => Some(Path::new(folder).join(FOLDER)),
            // It is large and can be had again: nobody wants it on every computer they
            // sign in to, or in a backup.
            None => ProjectDirs::from("", "", if cfg!(target_os = "macos") { ID } else { NAME })
                .map(|places| places.cache_dir().join(FOLDER)),
        };
        Self::at(folder, EngineSource::here())
    }

    fn at(folder: Option<PathBuf>, source: EngineSource) -> Self {
        Self {
            folder: folder.map(Into::into),
            source,
        }
    }

    /// Takes away what earlier versions of the app left here.
    pub(super) fn tidy(&self) {
        let entries = self.folder.as_deref().map(fs::read_dir);
        for entry in entries.into_iter().flatten().flatten().flatten() {
            if entry.file_name() != ENGINE && entry.file_name() != LOADING {
                discard(&entry.path());
            }
        }
    }

    /// The program, ready to be started. Says how far it is.
    pub(super) async fn program(
        &self,
        state: &watch::Sender<EngineState>,
    ) -> Result<Program, Missing> {
        let folder = self.folder.as_deref().ok_or(Missing::NoRoom)?;
        let running = folder.join(RUNNING);
        fs::create_dir_all(&running).map_err(|error| no_room(&error))?;
        // It takes only a folder that is named in full, and as text.
        let running = std::path::absolute(running).ok();
        let running = running.and_then(|path| path.into_os_string().into_string().ok());
        let running = running.ok_or(Missing::NoRoom)?;

        let setting = std::env::var(LOCATION).ok();
        let setting = setting.filter(|path| !path.is_empty());
        let program = match setting {
            Some(path) => with_settings(Program::new(PROGRAM, path)),
            None => self.own(folder, state).await?,
        };
        state.send_replace(EngineState::Ready);
        Ok(program.with_argument(running))
    }

    async fn own(
        &self,
        folder: &Path,
        state: &watch::Sender<EngineState>,
    ) -> Result<Program, Missing> {
        let small = std::env::current_exe().map(|app| app.with_file_name(file_name()));
        let small = small.ok().filter(|it| it.exists());
        let small = small.ok_or(Missing::NotMade)?;
        let chromium = folder.join(ENGINE);
        if !chromium.exists() {
            self.bring(folder, &chromium, state).await?;
        }
        let arranged = spawn_blocking(move || arrange(&small, &chromium)).await;
        let arranged = arranged.unwrap_or_else(|error| Err(io::Error::other(error)));
        arranged.map_err(|error| no_room(&error))
    }

    /// Loads it and unpacks it.
    async fn bring(
        &self,
        folder: &Path,
        chromium: &Path,
        state: &watch::Sender<EngineState>,
    ) -> Result<(), Missing> {
        let loading = folder.join(LOADING);
        state.send_replace(EngineState::Loading {
            received: 0,
            total: 0,
        });
        let came = |received, total| {
            state.send_replace(EngineState::Loading { received, total });
        };
        let pack = self.source.load(&loading, came).await.map_err(|trouble| {
            tracing::warn!(error = %trouble, "the engine for pages is not here");
            match trouble {
                Trouble::Disk(_) => Missing::NoRoom,
                _ => Missing::NotLoaded,
            }
        })?;
        let pack = pack.ok_or(Missing::NotMade)?;
        state.send_replace(EngineState::Unpacking);
        let chromium = chromium.to_owned();
        let unpacked = spawn_blocking(move || {
            unpack(pack, &chromium)?;
            discard(&loading);
            io::Result::Ok(())
        });
        let unpacked = unpacked.await;
        let unpacked = unpacked.unwrap_or_else(|error| Err(io::Error::other(error)));
        unpacked.map_err(|error| no_room(&error))
    }
}

fn no_room(error: &io::Error) -> Missing {
    tracing::warn!(%error, "there is no place for the engine for pages");
    Missing::NoRoom
}

/// What is still in use goes the next time.
fn discard(path: &Path) {
    let result = if path.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    if let Err(error) = result {
        tracing::info!(%error, "something of an engine for pages stays for now");
    }
}

/// Unpacks what a release has. The folder is only there when everything is in it.
fn unpack(pack: File, target: &Path) -> io::Result<()> {
    let partial = target.with_extension("partial");
    if partial.exists() {
        fs::remove_dir_all(&partial)?;
    }
    fs::create_dir_all(&partial)?;
    let mut archive = tar::Archive::new(XzReader::new(BufReader::new(pack), false));
    archive.set_preserve_mtime(false);
    for entry in archive.entries()? {
        let mut entry = entry?;
        let kind = entry.header().entry_type();
        // Whoever signed it puts nothing else in.
        if !(kind.is_file() || kind.is_dir()) || !entry.unpack_in(&partial)? {
            return Err(io::Error::other(
                "the engine has something that is no file of it",
            ));
        }
    }
    fs::rename(partial, target)
}

/// The part that comes with the app: `bootstrap.exe` of CEF loads it on Windows.
const fn file_name() -> &'static str {
    if cfg!(windows) {
        "veyvox-embed.dll"
    } else {
        PROGRAM
    }
}

/// Puts both parts together. Windows only starts Chromium in a sandbox if a program of CEF
/// does it, which finds the other part beside it.
#[cfg(windows)]
fn arrange(small: &Path, chromium: &Path) -> io::Result<Program> {
    let program = chromium.join("veyvox-embed.exe");
    put(&chromium.join("bootstrap.exe"), &program)?;
    put(small, &chromium.join(file_name()))?;
    Ok(with_settings(Program::new(PROGRAM, program)))
}

/// Tells the program where the other part is.
#[cfg(not(windows))]
fn arrange(small: &Path, chromium: &Path) -> io::Result<Program> {
    /// Tells the program where Chromium is.
    const CHROMIUM: &str = "VEYVOX_EMBED_ENGINE";
    /// Where Linux looks for libraries first.
    const LIBRARIES: &str = "LD_LIBRARY_PATH";

    let chromium = chromium.to_str().ok_or(io::ErrorKind::InvalidFilename)?;
    let program =
        with_settings(Program::new(PROGRAM, small.to_owned())).with_variable(CHROMIUM, chromium);
    if !cfg!(target_os = "linux") {
        return Ok(program);
    }
    let others = std::env::var(LIBRARIES).unwrap_or_default();
    let libraries = [chromium, &others].join(if others.is_empty() { "" } else { ":" });
    Ok(program.with_variable(LIBRARIES, libraries))
}

/// Copies a file, unless the same is there already: that one can be running.
#[cfg(windows)]
fn put(from: &Path, to: &Path) -> io::Result<()> {
    let bytes = fs::read(from)?;
    if fs::read(to).is_ok_and(|there| there == bytes) {
        return Ok(());
    }
    fs::write(to, bytes)
}

#[cfg(test)]
mod tests {
    use lzma_rust2::{XzOptions, XzWriter};
    use veyvox_update::{Arch, Digest, Kind, Package, System};

    use super::*;
    use crate::update::testing::{Answer, Shop};

    fn pack(files: &[(&str, &str)]) -> Vec<u8> {
        let writer = XzWriter::new(Vec::new(), XzOptions::with_preset(0)).unwrap();
        let mut archive = tar::Builder::new(writer);
        for (name, content) in files {
            let mut header = tar::Header::new_gnu();
            // `append_data` refuses a path that leads out.
            header.as_mut_bytes()[..name.len()].copy_from_slice(name.as_bytes());
            header.set_size(content.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            archive.append(&header, content.as_bytes()).unwrap();
        }
        archive.into_inner().unwrap().finish().unwrap()
    }

    fn package(pack: &[u8], kind: Kind) -> Package {
        Package {
            system: System::Linux,
            arch: Arch::X64,
            kind,
            name: "engine.tar.xz".to_owned(),
            size: pack.len() as u64,
            sha256: Digest::of(pack),
        }
    }

    fn shelf(shop: &Shop, folder: &Path) -> Shelf {
        let source = EngineSource {
            address: Some(shop.address.clone()),
            key: Some(shop.key()),
            own: "2.0.0".parse().ok(),
            computer: Some((System::Linux, Arch::X64)),
        };
        Shelf::at(Some(folder.to_owned()), source)
    }

    async fn bring(shelf: &Shelf, folder: &Path) -> (Result<(), Missing>, EngineState) {
        let state = watch::Sender::default();
        let result = shelf.bring(folder, &folder.join(ENGINE), &state).await;
        let last = *state.borrow();
        (result, last)
    }

    #[tokio::test]
    async fn the_engine_of_this_version_is_loaded_and_unpacked() {
        let (shop, home) = (Shop::open().await, tempfile::tempdir().unwrap());
        let pack = pack(&[("libcef.so", "chromium"), ("locales/en.pak", "words")]);
        shop.publish("2.0.0", vec![package(&pack, Kind::Engine)]);
        shop.put("engine.tar.xz", Answer::File(pack));
        let shelf = shelf(&shop, home.path());

        let result = bring(&shelf, home.path()).await;

        assert_eq!(result, (Ok(()), EngineState::Unpacking));
        let engine = home.path().join(ENGINE);
        assert_eq!(
            fs::read_to_string(engine.join("libcef.so")).unwrap(),
            "chromium"
        );
        assert_eq!(
            fs::read_to_string(engine.join("locales/en.pak")).unwrap(),
            "words"
        );
        // Nothing else stays.
        assert_eq!(fs::read_dir(home.path()).unwrap().count(), 1);
    }

    #[tokio::test]
    async fn an_engine_that_is_not_for_this_app_is_not_used() {
        let (shop, home) = (Shop::open().await, tempfile::tempdir().unwrap());
        let pack = pack(&[("libcef.so", "chromium")]);
        shop.put("engine.tar.xz", Answer::File(pack.clone()));
        let shelf = shelf(&shop, home.path());

        assert_eq!(bring(&shelf, home.path()).await.0, Err(Missing::NotMade));
        shop.publish("2.0.0", vec![package(&pack, Kind::Deb)]);
        assert_eq!(bring(&shelf, home.path()).await.0, Err(Missing::NotMade));
        // One of these has a good signature too, and holes that were closed since.
        shop.publish("1.0.0", vec![package(&pack, Kind::Engine)]);
        assert_eq!(bring(&shelf, home.path()).await.0, Err(Missing::NotMade));
    }

    #[tokio::test]
    async fn an_engine_that_somebody_changed_is_not_used() {
        let (shop, home) = (Shop::open().await, tempfile::tempdir().unwrap());
        let genuine = pack(&[("libcef.so", "chromium")]);
        shop.publish("2.0.0", vec![package(&genuine, Kind::Engine)]);
        shop.put(
            "engine.tar.xz",
            Answer::File(pack(&[("libcef.so", "chromiun")])),
        );
        let shelf = shelf(&shop, home.path());

        assert_eq!(bring(&shelf, home.path()).await.0, Err(Missing::NotLoaded));
        assert!(!home.path().join(ENGINE).exists());

        let other = Shop::open().await;
        other.publish("2.0.0", vec![package(&genuine, Kind::Engine)]);
        other.put("engine.tar.xz", Answer::File(genuine));
        let mut shelf = shelf;
        shelf.source.address = Some(other.address.clone());
        assert_eq!(bring(&shelf, home.path()).await.0, Err(Missing::NotLoaded));
    }

    #[test]
    fn nothing_is_unpacked_outside_of_its_folder() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("pack");
        fs::write(
            &file,
            pack(&[("libcef.so", "chromium"), ("../evil", "evil")]),
        )
        .unwrap();

        let target = home.path().join(ENGINE);
        assert!(unpack(File::open(&file).unwrap(), &target).is_err());

        assert!(!target.exists() && !home.path().join("evil").exists());
    }

    #[tokio::test]
    async fn what_older_versions_used_goes_away() {
        let (shop, home) = (Shop::open().await, tempfile::tempdir().unwrap());
        for name in [ENGINE, "1.0.0", RUNNING] {
            fs::create_dir(home.path().join(name)).unwrap();
        }
        fs::write(home.path().join("1.0.0/libcef.so"), "old").unwrap();

        shelf(&shop, home.path()).tidy();

        let left: Vec<_> = fs::read_dir(home.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(left, [ENGINE]);
    }

    #[cfg(windows)]
    #[test]
    fn both_parts_are_put_together() {
        let home = tempfile::tempdir().unwrap();
        fs::write(home.path().join("bootstrap.exe"), "of CEF").unwrap();
        let small = home.path().join("new.dll");
        fs::write(&small, "new").unwrap();
        fs::write(home.path().join(file_name()), "old").unwrap();

        arrange(&small, home.path()).unwrap();

        let there = |name| fs::read_to_string(home.path().join(name)).unwrap();
        assert_eq!(there("veyvox-embed.exe"), "of CEF");
        assert_eq!(there("veyvox-embed.dll"), "new");
    }
}
