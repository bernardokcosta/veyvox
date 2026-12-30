//! What every package has in it: the three programs and what their licences ask for.

use std::{
    env, fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context as _, Result, bail};
use veyvox_update::Arch;

use crate::crates;

/// Which icons there are for Linux, in pixels.
pub(crate) const ICON_SIZES: [u32; 8] = [16, 32, 48, 64, 128, 256, 512, 1024];

/// What a package is made of, and where it goes.
#[derive(Debug, Clone)]
pub(crate) struct Order {
    pub(crate) arch: Arch,
    /// The program that `cargo build -p veyvox-desktop` made.
    pub(crate) app: PathBuf,
    /// And that of `cargo build -p veyvox-call-host`.
    pub(crate) engine: PathBuf,
    /// And that of `cargo build -p veyvox-embed`: a library on Windows. Chromium, which it
    /// needs, is no part of a package, see [`crate::engine`].
    pub(crate) embed: PathBuf,
    /// The folder with the WebRTC that is in the engine.
    pub(crate) webrtc: PathBuf,
    /// Where downloads stay for the next time.
    pub(crate) cache: PathBuf,
    /// Where the package goes.
    pub(crate) out: PathBuf,
}

impl Order {
    pub(crate) fn webrtc_licence(&self) -> PathBuf {
        self.webrtc.join("LICENSE.md")
    }
}

/// The folder of the repository: this program only runs where it was built.
pub(crate) fn repository() -> PathBuf {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent();
    crates
        .and_then(Path::parent)
        .unwrap_or(crates.unwrap_or(Path::new(".")))
        .to_owned()
}

/// The folder with the icons that `scripts/gen-icons.mjs` draws.
pub(crate) fn icons() -> PathBuf {
    repository().join("packages/desktop/build")
}

/// Puts the programs into a folder under these names, for one that people run from. They are
/// in the order of [`Order`].
///
/// # Errors
///
/// If one is missing or cannot be copied.
pub(crate) fn put_programs(order: &Order, folder: &Path, names: [&str; 3]) -> Result<()> {
    let programs = [&order.app, &order.engine, &order.embed];
    programs
        .into_iter()
        .zip(names)
        .try_for_each(|(program, name)| put(program, &folder.join(name), Access::Run))
}

/// Puts the licences of everything in the programs into a folder. That of WebRTC is this file.
///
/// # Errors
///
/// If one is missing or cannot be copied.
pub(crate) fn put_licences(webrtc: &Path, folder: &Path) -> Result<()> {
    let repository = repository();
    let ours = [
        ("LICENSE", "LICENSE.txt"),
        ("NOTICE", "NOTICE.txt"),
        ("packages/web/public/fonts/OFL.txt", "LICENSE.DMSans.txt"),
        (
            "packages/web/public/fonts/Inter-OFL.txt",
            "LICENSE.Inter.txt",
        ),
    ];
    for (from, to) in ours {
        put(&repository.join(from), &folder.join(to), Access::Read)?;
    }
    let crates = folder.join("LICENSE.crates.txt");
    write(&crates, crates::licences()?, Access::Read)?;
    put(webrtc, &folder.join("LICENSE.webrtc.md"), Access::Read)
}

/// Who can do what with a file on Linux and macOS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Access {
    Read,
    Run,
}

/// Copies a file and makes the folders on the way.
///
/// # Errors
///
/// If it is missing, empty, or cannot be written.
pub(crate) fn put(from: &Path, to: &Path, access: Access) -> Result<()> {
    let bytes = fs::read(from).with_context(|| from.display().to_string())?;
    if bytes.is_empty() {
        bail!("{} is empty", from.display());
    }
    write(to, bytes, access)
}

/// Writes a file and makes the folders on the way.
///
/// # Errors
///
/// If it cannot be written.
pub(crate) fn write(to: &Path, bytes: impl AsRef<[u8]>, access: Access) -> Result<()> {
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(to, bytes).with_context(|| to.display().to_string())?;
    set_access(to, access)
}

#[cfg(unix)]
fn set_access(file: &Path, access: Access) -> Result<()> {
    use std::os::unix::fs::PermissionsExt as _;

    let mode = match access {
        Access::Read => 0o644,
        Access::Run => 0o755,
    };
    fs::set_permissions(file, fs::Permissions::from_mode(mode))?;
    Ok(())
}

#[cfg(not(unix))]
#[expect(clippy::unnecessary_wraps, reason = "it can fail on the other systems")]
const fn set_access(_file: &Path, _access: Access) -> Result<()> {
    Ok(())
}

/// The size of everything below a folder, in kilobytes, as installers write it down.
///
/// # Errors
///
/// If it cannot be read.
pub(crate) fn kilobytes(folder: &Path) -> Result<u64> {
    fn bytes(folder: &Path) -> std::io::Result<u64> {
        fs::read_dir(folder)?.try_fold(0, |sum, entry| {
            let entry = entry?;
            // A link counts for itself.
            let about = entry.metadata()?;
            let size = if about.is_dir() {
                bytes(&entry.path())?
            } else {
                about.len()
            };
            Ok(sum + size)
        })
    }
    Ok(bytes(folder)?.div_ceil(1024))
}

/// When this release was made, in seconds: `SOURCE_DATE_EPOCH` if it is set, so that the
/// same source makes the same package.
///
/// # Errors
///
/// If that is no number.
pub(crate) fn time() -> Result<u64> {
    match env::var("SOURCE_DATE_EPOCH") {
        Ok(text) => text.parse().context("SOURCE_DATE_EPOCH"),
        Err(_) => Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs()),
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    /// An order with programs that are none.
    pub(crate) fn order(folder: &Path, arch: Arch) -> Order {
        fs::write(folder.join("app"), "the app").unwrap();
        fs::write(folder.join("engine"), "the engine").unwrap();
        fs::write(folder.join("embed"), "the engine for pages").unwrap();
        fs::write(folder.join("LICENSE.md"), "WebRTC").unwrap();
        Order {
            arch,
            app: folder.join("app"),
            engine: folder.join("engine"),
            embed: folder.join("embed"),
            webrtc: folder.to_owned(),
            cache: folder.join("cache"),
            out: folder.join("out"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_package_has_the_programs_and_every_licence() {
        let folder = tempfile::tempdir().unwrap();
        let order = testing::order(folder.path(), Arch::X64);
        let stage = folder.path().join("stage");

        put_programs(&order, &stage, ["veyvox", "veyvox-call", "veyvox-embed"]).unwrap();
        put_licences(&order.webrtc_licence(), &stage).unwrap();

        assert_eq!(fs::read_to_string(stage.join("veyvox")).unwrap(), "the app");
        assert_eq!(
            fs::read_to_string(stage.join("veyvox-call")).unwrap(),
            "the engine"
        );
        assert!(stage.join("veyvox-embed").exists());
        let licence = fs::read_to_string(stage.join("LICENSE.txt")).unwrap();
        assert!(licence.contains("GNU AFFERO GENERAL PUBLIC LICENSE"));
        assert!(stage.join("NOTICE.txt").exists() && stage.join("LICENSE.webrtc.md").exists());
        assert!(kilobytes(&stage).unwrap() > 30);
    }

    #[test]
    fn a_program_that_is_missing_or_empty_makes_no_package() {
        let folder = tempfile::tempdir().unwrap();
        let mut order = testing::order(folder.path(), Arch::X64);
        fs::write(&order.engine, "").unwrap();
        assert!(put_programs(&order, folder.path(), ["a", "b", "c"]).is_err());

        order.engine = folder.path().join("nowhere");
        assert!(put_programs(&order, folder.path(), ["a", "b", "c"]).is_err());
    }

    #[test]
    fn every_icon_is_there() {
        for size in ICON_SIZES {
            assert!(icons().join(format!("icons/{size}x{size}.png")).exists());
        }
    }
}
