//! The app in one file that runs without an installation.

use std::{
    fs::{self, File, OpenOptions},
    io,
    path::PathBuf,
    process::Command,
};

use anyhow::Result;
use veyvox_update::Kind;

use super::{EMBED, ENGINE, ID, PROGRAM, link, out, put_entry};
use crate::{
    downloads::runtime,
    run::run,
    staging::{self, Access, Order},
};

/// What the file starts. The updater of Electron runs the new file once with this variable
/// and waits until it ends: without the first lines the old app would stand still for as
/// long as the new one is open.
const APP_RUN: &str = r#"#!/bin/sh
if [ "$APPIMAGE_EXIT_AFTER_INSTALL" = true ]; then
    exit 0
fi

here="${APPDIR:-$(dirname "$(readlink -f "$0")")}"
exec "$here/usr/bin/veyvox" "$@"
"#;

/// Makes the file. Needs `mksquashfs`.
///
/// # Errors
///
/// If something is missing or `mksquashfs` refuses it.
pub(crate) fn package(order: &Order) -> Result<PathBuf> {
    let work = tempfile::tempdir()?;
    let root = work.path().join("root");
    let programs = root.join("usr/bin");
    staging::put_programs(order, &programs, [PROGRAM, ENGINE, EMBED])?;
    staging::put_licences(&order.webrtc_licence(), &root.join("usr/share/doc/veyvox"))?;
    put_entry(&root, "AppRun")?;
    staging::write(&root.join("AppRun"), APP_RUN, Access::Run)?;
    // Programs that put such files into the menu look for these at the top.
    let entry = format!("{ID}.desktop");
    link(
        &format!("usr/share/applications/{entry}"),
        &root.join(&entry),
    )?;
    let icon = "usr/share/icons/hicolor/256x256/apps/veyvox.png";
    link(icon, &root.join("veyvox.png"))?;
    link(icon, &root.join(".DirIcon"))?;

    let contents = work.path().join("contents");
    let mut squash = Command::new("mksquashfs");
    squash
        .arg(&root)
        .arg(&contents)
        .args(["-root-owned", "-noappend", "-no-progress", "-quiet"])
        .args(["-comp", "zstd", "-Xcompression-level", "19", "-b", "1M"])
        // It gives every file and the whole this time.
        .env("SOURCE_DATE_EPOCH", staging::time()?.to_string());
    super::set_times(&root)?;
    run(&mut squash)?;

    let file = out(order, Kind::AppImage)?;
    staging::put(&runtime(order.arch).get(&order.cache)?, &file, Access::Run)?;
    let mut whole = OpenOptions::new().append(true).open(&file)?;
    io::copy(&mut File::open(&contents)?, &mut whole)?;
    fs::remove_file(contents)?;
    Ok(file)
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use std::{path::Path, process::Stdio};

    use super::*;

    /// Runs the script beside a program that writes down what it gets.
    fn app_run(folder: &Path, exits: Option<&str>) -> String {
        let program = folder.join("usr/bin/veyvox");
        staging::write(&program, "#!/bin/sh\necho \"started $*\"\n", Access::Run).unwrap();
        staging::write(&folder.join("AppRun"), APP_RUN, Access::Run).unwrap();
        let mut run = Command::new(folder.join("AppRun"));
        run.args(["--hidden", "veyvox://a b"]).stdin(Stdio::null());
        if let Some(value) = exits {
            run.env("APPIMAGE_EXIT_AFTER_INSTALL", value);
        }
        let output = run.output().unwrap();
        assert!(output.status.success());
        String::from_utf8(output.stdout).unwrap()
    }

    #[test]
    fn it_starts_the_app_with_all_arguments() {
        let folder = tempfile::tempdir().unwrap();

        assert_eq!(
            app_run(folder.path(), None),
            "started --hidden veyvox://a b\n"
        );
    }

    #[test]
    fn it_ends_at_once_when_the_updater_of_electron_only_wants_it_in_place() {
        let folder = tempfile::tempdir().unwrap();

        assert_eq!(app_run(folder.path(), Some("true")), "");
    }
}
