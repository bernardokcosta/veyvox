//! Where the app keeps its files.

use std::{ffi::OsStr, path::PathBuf};

use anyhow::Context as _;
use directories::ProjectDirs;
use veyvox_native::files::Files;
use veyvox_platform::identity::{ID, NAME};

/// Opens the usual folder of this app, or another.
pub(crate) fn open(folder: Option<&OsStr>) -> anyhow::Result<Files> {
    let folder = match folder {
        Some(folder) => PathBuf::from(folder),
        // On macOS the old app, which is not written in Rust, has a folder with that
        // name, and nothing of it is touched.
        None => ProjectDirs::from("", "", if cfg!(target_os = "macos") { ID } else { NAME })
            .context("this account has no folder of its own")?
            .config_dir()
            .to_owned(),
    };
    Files::open(&folder)
}
