//! The packages for Linux.

pub(crate) mod appimage;
pub(crate) mod deb;
pub(crate) mod rpm;

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::Result;
use veyvox_update::{Kind, System};

use crate::{
    release::{VERSION, file_name},
    run::run,
    staging::{self, Access, ICON_SIZES, Order},
};

/// The id of the app: what desktops know its windows, its notices and its file by. The same
/// as `veyvox_platform::identity::ID`.
const ID: &str = "io.github.bernardokcosta.veyvox";
/// Where .deb and .rpm put the app, as those of Electron did: what starts with the desktop
/// has this written down.
const HOME: &str = "opt/Veyvox";
/// The program, also as people type it.
const PROGRAM: &str = "veyvox";
const ENGINE: &str = "veyvox-call";
const EMBED: &str = "veyvox-embed";
/// One line about the app, for lists of packages.
const SUMMARY: &str = "Chat, calls and games on a server of your own";
const DESCRIPTION: &str = "Veyvox is a self-hosted place to talk: text, voice, video and shared\n\
                           screens, with a server that you or somebody you know runs.";

/// The entry in the menu of the desktop, which also says that the app opens its links.
fn entry(exec: &str) -> String {
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Veyvox\n\
         Comment={SUMMARY}\n\
         Exec={exec} %U\n\
         Icon={PROGRAM}\n\
         Terminal=false\n\
         StartupNotify=true\n\
         StartupWMClass={ID}\n\
         Categories=Network;InstantMessaging;\n\
         MimeType=x-scheme-handler/veyvox;x-scheme-handler/backspace;\n"
    )
}

/// Puts the entry and the icons where desktops look for them.
fn put_entry(root: &Path, exec: &str) -> Result<()> {
    let share = root.join("usr/share");
    let file = share.join(format!("applications/{ID}.desktop"));
    staging::write(&file, entry(exec), Access::Read)?;
    for size in ICON_SIZES {
        let size = format!("{size}x{size}");
        let from = staging::icons().join(format!("icons/{size}.png"));
        let to = share.join(format!("icons/hicolor/{size}/apps/{PROGRAM}.png"));
        staging::put(&from, &to, Access::Read)?;
    }
    Ok(())
}

/// Everything that .deb and .rpm install.
fn put_system(order: &Order, root: &Path) -> Result<()> {
    let home = root.join(HOME);
    staging::put_programs(order, &home, [PROGRAM, ENGINE, EMBED])?;
    staging::put_licences(&order.webrtc_licence(), &home)?;
    put_entry(root, &format!("/{HOME}/{PROGRAM}"))?;
    // The updater of 1.18 starts the app by its old name after it has installed this.
    link(PROGRAM, &home.join("Backspace Fork"))?;
    link(
        &format!("/{HOME}/{PROGRAM}"),
        &root.join("usr/bin").join(PROGRAM),
    )
}

#[cfg(unix)]
fn link(target: &str, at: &Path) -> Result<()> {
    if let Some(folder) = at.parent() {
        fs::create_dir_all(folder)?;
    }
    std::os::unix::fs::symlink(target, at)?;
    Ok(())
}

#[cfg(not(unix))]
fn link(_target: &str, at: &Path) -> Result<()> {
    anyhow::bail!("{} can only be made on Linux", at.display())
}

/// Where the package goes. The folder is there afterwards, and no older package.
fn out(order: &Order, kind: Kind) -> Result<PathBuf> {
    fs::create_dir_all(&order.out)?;
    let file = std::path::absolute(order.out.join(file_name(
        VERSION,
        System::Linux,
        kind,
        order.arch,
    )))?;
    if file.exists() {
        fs::remove_file(&file)?;
    }
    Ok(file)
}

/// Gives every file the time of the release, so the same source makes the same package.
fn set_times(root: &Path) -> Result<()> {
    let time = format!("--date=@{}", staging::time()?);
    let mut find = Command::new("find");
    find.arg(root)
        .args(["-exec", "touch", "--no-dereference", &time, "{}", "+"]);
    run(&mut find)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktops_find_the_windows_and_the_links_of_the_app() {
        let entry = entry("/opt/Veyvox/veyvox");

        for line in [
            "Exec=/opt/Veyvox/veyvox %U",
            "Icon=veyvox",
            "StartupWMClass=io.github.bernardokcosta.veyvox",
            "MimeType=x-scheme-handler/veyvox;x-scheme-handler/backspace;",
        ] {
            assert!(entry.lines().any(|it| it == line), "{line}");
        }
    }

    /// The app calls itself this, and desktops compare the two.
    #[test]
    fn the_id_is_the_one_that_the_app_has() {
        let identity = include_str!("../../../platform/src/identity.rs");

        assert!(identity.contains(&format!("\"{ID}\"")));
    }

    #[cfg(unix)]
    #[test]
    fn it_is_installed_where_the_app_of_electron_was() {
        let folder = tempfile::tempdir().unwrap();
        let order = staging::testing::order(folder.path(), veyvox_update::Arch::X64);
        let root = folder.path().join("root");

        put_system(&order, &root).unwrap();

        let target = |path: &str| fs::read_link(root.join(path)).unwrap();
        assert_eq!(target("usr/bin/veyvox"), Path::new("/opt/Veyvox/veyvox"));
        assert_eq!(target("opt/Veyvox/Backspace Fork"), Path::new("veyvox"));
        assert!(root.join("opt/Veyvox/veyvox-call").exists());
        assert!(root.join("opt/Veyvox/veyvox-embed").exists());
        let entry = format!("usr/share/applications/{ID}.desktop");
        assert!(root.join(entry).exists());
        let icon = "usr/share/icons/hicolor/256x256/apps/veyvox.png";
        assert!(root.join(icon).exists());
    }
}
