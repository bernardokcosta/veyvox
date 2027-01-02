//! The folder with the version that is loading or ready. There is never more than one.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read as _, Seek as _},
    path::{Path, PathBuf},
};

use sha2::{Digest as _, Sha256};
use veyvox_platform::links::Link;
use veyvox_update::{Digest, Package, Version};

use super::trouble::Trouble;

const CHUNK: usize = 128 * 1024;

#[derive(Debug, Clone)]
pub(super) struct Store(PathBuf);

impl Store {
    /// Nothing is made before there is something to keep.
    pub(super) const fn new(folder: PathBuf) -> Self {
        Self(folder)
    }

    pub(super) fn folder(&self) -> &Path {
        &self.0
    }

    pub(super) fn whole(&self, package: &Package) -> PathBuf {
        self.0.join(&package.name)
    }

    pub(super) fn part(&self, package: &Package) -> PathBuf {
        self.0.join(format!("{}.part", package.name))
    }

    /// Makes room: only what belongs to this package stays. A file that is in use, such as
    /// the setup that is still finishing, goes the next time.
    pub(super) fn keep_only(&self, package: Option<&Package>) {
        let wanted = package.map(|package| [self.whole(package), self.part(package)]);
        let Ok(files) = fs::read_dir(&self.0) else {
            // There is no folder yet.
            return;
        };
        for file in files.flatten() {
            let path = file.path();
            let is_wanted = wanted.as_ref().is_some_and(|it| it.contains(&path));
            if !is_wanted && let Err(error) = fs::remove_file(&path) {
                tracing::info!(%error, "an old package stays for now");
            }
        }
    }

    /// Which version was installed last without anybody asking for it.
    pub(super) fn tried(&self) -> Option<Version> {
        let text = fs::read_to_string(self.note()).ok()?;
        text.lines().next()?.trim().parse().ok()
    }

    /// Notes that this one is being installed, and the link that this start was to open.
    pub(super) fn note_try(&self, version: Version, link: Option<&Link>) -> io::Result<()> {
        let link = link.map_or_else(String::new, |link| format!("\n{link}"));
        fs::write(self.note(), format!("{version}{link}"))
    }

    /// The link that the start before this one left behind when it installed this version. Only
    /// the first who asks gets it.
    pub(super) fn take_link(&self, own: Version) -> Option<Link> {
        let text = fs::read_to_string(self.note()).ok()?;
        let link = text.lines().nth(1)?;
        if let Err(error) = fs::write(self.note(), text.lines().next()?) {
            // It would come again with every start.
            tracing::warn!(%error, "a link from before the update is not opened");
            return None;
        }
        Link::read(link).filter(|_| self.tried() == Some(own))
    }

    /// Beside the folder: everything in that goes when a package does.
    fn note(&self) -> PathBuf {
        self.0.with_extension("tried")
    }

    /// Opens a package and looks at every byte of it once more: since it was loaded, any
    /// program of this person could have changed it. On Windows nobody can write to it,
    /// replace it or remove it for as long as the file is open, here or in a program that
    /// got it.
    pub(super) fn take(&self, package: &Package) -> Result<File, Trouble> {
        let mut file = guarded().open(self.whole(package))?;
        if file.metadata()?.len() != package.size {
            return Err(Trouble::Damaged);
        }
        let digest = Digest::from(<[u8; 32]>::from(digest(&mut file)?.finalize()));
        if digest != package.sha256 {
            return Err(Trouble::Damaged);
        }
        file.rewind()?;
        Ok(file)
    }
}

/// Everything from here to the end of a file.
pub(super) fn digest(file: &mut File) -> io::Result<Sha256> {
    let mut hasher = Sha256::new();
    let mut chunk = vec![0; CHUNK];
    loop {
        let length = file.read(&mut chunk)?;
        if length == 0 {
            return Ok(hasher);
        }
        hasher.update(&chunk[..length]);
    }
}

#[cfg(windows)]
fn guarded() -> OpenOptions {
    use std::os::windows::fs::OpenOptionsExt as _;

    /// Others may only read.
    const FILE_SHARE_READ: u32 = 1;
    let mut options = OpenOptions::new();
    options.read(true).share_mode(FILE_SHARE_READ);
    options
}

/// Elsewhere what is installed is a copy, made of the bytes that were looked at.
#[cfg(not(windows))]
fn guarded() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.read(true);
    options
}

#[cfg(test)]
pub(super) mod tests {
    use veyvox_update::{Arch, Kind, System};

    use super::*;

    pub(in crate::update) fn package(name: &str, content: &[u8]) -> Package {
        Package {
            system: System::Windows,
            arch: Arch::X64,
            kind: Kind::Setup,
            name: name.to_owned(),
            size: content.len() as u64,
            sha256: Digest::of(content),
        }
    }

    /// A folder with one package that is ready.
    pub(in crate::update) fn filled(content: &[u8]) -> (tempfile::TempDir, Store, Package) {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::new(folder.path().join("update"));
        let package = package("new.exe", content);
        fs::create_dir(store.folder()).unwrap();
        fs::write(store.whole(&package), content).unwrap();
        (folder, store, package)
    }

    #[test]
    fn only_one_version_is_kept() {
        let (_folder, store, package) = filled(b"abc");
        fs::write(store.part(&package), "a").unwrap();
        fs::write(store.folder().join("old.exe"), "old").unwrap();
        fs::write(store.folder().join("old.exe.part"), "o").unwrap();
        let count = || fs::read_dir(store.folder()).unwrap().count();

        store.keep_only(Some(&package));
        assert_eq!(count(), 2);
        assert!(store.whole(&package).exists());
        store.keep_only(None);
        assert_eq!(count(), 0);
    }

    #[test]
    fn a_folder_that_is_not_there_yet_is_no_trouble() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::new(folder.path().join("update"));
        store.keep_only(None);
        assert!(!store.folder().exists());
    }

    #[test]
    fn a_package_that_changed_after_it_was_loaded_is_not_taken() {
        let (_folder, store, package) = filled(b"abc");
        assert!(store.take(&package).is_ok());

        fs::write(store.whole(&package), "abd").unwrap();
        assert!(matches!(store.take(&package), Err(Trouble::Damaged)));
        fs::write(store.whole(&package), "abcd").unwrap();
        assert!(matches!(store.take(&package), Err(Trouble::Damaged)));
        fs::remove_file(store.whole(&package)).unwrap();
        assert!(matches!(store.take(&package), Err(Trouble::Disk(_))));
    }

    #[test]
    fn a_link_waits_for_the_new_version_and_is_opened_once() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::new(folder.path().join("update"));
        let (old, new) = ("1.0.0".parse().unwrap(), "2.0.0".parse().unwrap());
        let link = Link::Join("abc@example.com:3000".into());
        assert_eq!(store.take_link(new), None);

        store.note_try(new, Some(&link)).unwrap();
        assert_eq!(store.tried(), Some(new));
        assert_eq!(store.take_link(new), Some(link.clone()));
        assert_eq!(store.take_link(new), None);
        assert_eq!(store.tried(), Some(new));

        // What was not installed has nothing to open later.
        store.note_try(new, Some(&link)).unwrap();
        assert_eq!(store.take_link(old), None);
        assert_eq!(store.take_link(new), None);

        store.note_try(new, None).unwrap();
        assert_eq!(store.take_link(new), None);
    }

    #[cfg(windows)]
    #[test]
    fn nobody_changes_a_package_that_is_taken() {
        let (_folder, store, package) = filled(b"abc");
        let path = store.whole(&package);
        let held = store.take(&package).unwrap();

        assert!(fs::write(&path, "evil").is_err());
        assert!(fs::remove_file(&path).is_err());
        assert!(fs::rename(&path, path.with_extension("old")).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"abc");

        drop(held);
        assert!(fs::remove_file(&path).is_ok());
    }
}
