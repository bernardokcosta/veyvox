//! Puts a new version in the place of this one.

use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use sha2::{Digest as _, Sha256};
use tempfile::NamedTempFile;
use veyvox_update::{Digest, Package};

use super::{store::Store, trouble::Trouble, way::Place};

/// Says that somebody uses the app, and that this is only a newer version of it.
const UPDATED: &str = "--updated";
/// Asks nothing and shows nothing.
const SILENT: &str = "/S";
/// Starts the app after a silent setup, which else does not.
const RUN_AFTER: &str = "--force-run";

/// What follows once this app has ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum After {
    /// Everything is up to the setup, which waits for that end.
    Setup,
    /// This is the app now.
    Replaced(PathBuf),
}

/// Installs a package. A setup then starts the app if it `starts_again`; an `AppImage` has to
/// be started by whoever called this.
pub(super) fn install(
    place: &Place,
    store: &Store,
    package: &Package,
    starts_again: bool,
) -> Result<After, Trouble> {
    let file = store.take(package)?;
    match place {
        Place::Setup => {
            run_setup(&store.whole(package), file, starts_again)?;
            Ok(After::Setup)
        }
        Place::AppImage(old) => replace(file, package, old).map(After::Replaced),
    }
}

/// The words that installers made with electron-builder know, too.
fn arguments(starts_again: bool) -> Vec<&'static str> {
    let mut arguments = vec![UPDATED, SILENT];
    if starts_again {
        arguments.push(RUN_AFTER);
    }
    arguments
}

/// Starts the setup, and does not wait for it.
fn run_setup(path: &Path, held: File, starts_again: bool) -> io::Result<()> {
    let mut setup = Command::new(path);
    setup
        .args(arguments(starts_again))
        // It does not read it. But as long as it has this file, nobody can change it, and it
        // reads itself again and again.
        .stdin(Stdio::from(held))
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // It could not empty the folder of the app if it was in there.
    if let Some(folder) = path.parent() {
        setup.current_dir(folder);
    }
    setup.spawn().map(drop)
}

/// Puts a package in the place of an `AppImage`, and says where it is now. There is a whole
/// file at every moment, the old one or the new one.
fn replace(file: impl Read, package: &Package, old: &Path) -> Result<PathBuf, Trouble> {
    let folder = old
        .parent()
        .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
    let new = folder.join(new_name(old, &package.name));

    let mut written = NamedTempFile::new_in(folder)?;
    // What is run is what these bytes come to, whatever happens to the package meanwhile.
    if copy(file, &mut written)? != package.sha256 {
        return Err(Trouble::Damaged);
    }
    make_executable(written.as_file(), old)?;
    written.as_file().sync_all()?;
    written.persist(&new).map_err(|error| error.error)?;
    if new != old
        && let Err(error) = fs::remove_file(old)
    {
        tracing::warn!(%error, "the old version is still there");
    }
    keep_names(folder);
    Ok(new)
}

fn copy(mut from: impl Read, to: &mut impl Write) -> io::Result<Digest> {
    const CHUNK: usize = 128 * 1024;
    let mut hasher = Sha256::new();
    let mut chunk = vec![0; CHUNK];
    loop {
        let length = from.read(&mut chunk)?;
        if length == 0 {
            return Ok(Digest::from(<[u8; 32]>::from(hasher.finalize())));
        }
        hasher.update(&chunk[..length]);
        to.write_all(&chunk[..length])?;
    }
}

/// A file whose name has a version gets the name of the new one. Any other name was chosen
/// by somebody, and stays.
fn new_name(old: &Path, package: &str) -> String {
    match old.file_name().and_then(|name| name.to_str()) {
        Some(name) if !has_version(name) => name.to_owned(),
        _ => package.to_owned(),
    }
}

/// Whether there are three numbers with dots in between.
fn has_version(name: &str) -> bool {
    let numbers: Vec<&str> = name.split('.').collect();
    let is_digit = |letter: char| letter.is_ascii_digit();
    numbers.windows(3).any(|parts| {
        let [before, middle, after] = parts else {
            return false;
        };
        before.ends_with(is_digit)
            && !middle.is_empty()
            && middle.chars().all(is_digit)
            && after.starts_with(is_digit)
    })
}

/// Whoever could start the old one can start the new one.
#[cfg(unix)]
fn make_executable(new: &File, old: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;

    /// Its owner always can, or there would be no app after this.
    const OWNER: u32 = 0o700;
    /// Neither the group of the program nor root lends its rights to it.
    const PLAIN: u32 = 0o777;
    let mode = fs::metadata(old)?.permissions().mode();
    new.set_permissions(fs::Permissions::from_mode(mode & PLAIN | OWNER))
}

#[cfg(not(unix))]
#[expect(clippy::unnecessary_wraps, reason = "elsewhere it can fail")]
const fn make_executable(_new: &File, _old: &Path) -> io::Result<()> {
    Ok(())
}

/// The new name is on the disk too after this, when the power goes. It is there without
/// this as well, only later.
fn keep_names(folder: &Path) {
    #[cfg(unix)]
    if let Err(error) = File::open(folder).and_then(|folder| folder.sync_all()) {
        tracing::info!(%error, "the folder is written down later");
    }
    #[cfg(not(unix))]
    let _ = folder;
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::update::store::tests::filled;

    #[test]
    fn a_setup_is_told_what_it_is_for() {
        assert_eq!(arguments(true), ["--updated", "/S", "--force-run"]);
        // Whoever quits does not want the app back.
        assert_eq!(arguments(false), ["--updated", "/S"]);
    }

    #[rstest]
    #[case::with_a_version("Veyvox-1.19.0-linux-x86_64.AppImage", "new.exe")]
    #[case::chosen_by_somebody("chat.AppImage", "chat.AppImage")]
    #[case::two_numbers("veyvox2.0.AppImage", "veyvox2.0.AppImage")]
    fn an_app_image_keeps_a_name_that_somebody_gave_it(#[case] old: &str, #[case] new: &str) {
        let (folder, store, package) = filled(b"the new version");
        let old = folder.path().join(old);
        fs::write(&old, "the old version").unwrap();
        let place = Place::AppImage(old.clone());

        let after = install(&place, &store, &package, true).unwrap();

        let new = folder.path().join(new);
        assert_eq!(after, After::Replaced(new.clone()));
        assert_eq!(fs::read(&new).unwrap(), b"the new version");
        assert_eq!(old.exists(), old == new);
        // The folder with the package, and the app.
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 2);
    }

    #[test]
    fn an_app_image_that_cannot_be_replaced_stays() {
        let (folder, store, package) = filled(b"the new version");
        let old = folder.path().join("chat.AppImage");
        fs::write(&old, "the old version").unwrap();
        fs::write(store.whole(&package), "something else.").unwrap();

        let result = install(&Place::AppImage(old.clone()), &store, &package, true);

        assert!(matches!(result, Err(Trouble::Damaged)));
        // Nor if the package only changes while it is copied.
        let result = replace(&b"something else."[..], &package, &old);
        assert!(matches!(result, Err(Trouble::Damaged)));
        assert_eq!(fs::read(&old).unwrap(), b"the old version");
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn whoever_could_start_the_old_version_can_start_the_new_one() {
        use std::os::unix::fs::PermissionsExt as _;

        let (folder, store, package) = filled(b"the new version");
        let old = folder.path().join("chat.AppImage");
        fs::write(&old, "the old version").unwrap();
        for (before, after) in [(0o755, 0o755), (0o644, 0o744), (0o4755, 0o755)] {
            fs::set_permissions(&old, fs::Permissions::from_mode(before)).unwrap();
            install(&Place::AppImage(old.clone()), &store, &package, true).unwrap();
            let mode = fs::metadata(&old).unwrap().permissions().mode();
            assert_eq!(mode & 0o7777, after);
        }
    }

    /// A small program of Windows takes the place of the setup. It ends at once.
    #[cfg(windows)]
    #[test]
    fn a_setup_is_run_from_where_it_was_checked() {
        let folder = std::env::var_os("SystemRoot").unwrap();
        let program = fs::read(Path::new(&folder).join("System32").join("whoami.exe")).unwrap();
        let (_folder, store, package) = filled(&program);

        let after = install(&Place::Setup, &store, &package, true).unwrap();
        assert_eq!(after, After::Setup);

        fs::write(store.whole(&package), "no program").unwrap_or_default();
        let (_folder, store, package) = filled(b"no program at all");
        let result = install(&Place::Setup, &store, &package, true);
        assert!(matches!(result, Err(Trouble::Disk(_))));
    }
}
