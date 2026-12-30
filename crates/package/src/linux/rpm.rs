//! The package for Fedora, openSUSE and what comes from them.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context as _, Result};
use veyvox_update::{Arch, Kind};

use super::{DESCRIPTION, ID, SUMMARY, out, put_system, set_times};
use crate::{
    release::{HOMEPAGE, VERSION, sortable, spelled},
    run::run,
    staging::{self, Order},
};

/// Libraries that the programs open while they run. `rpmbuild` finds those that they are
/// linked with. The names of files are the same in every distribution, and those of
/// packages are not.
const REQUIRES: &[&str] = &[
    "libEGL.so.1()(64bit)",
    "libGL.so.1()(64bit)",
    "libX11-xcb.so.1()(64bit)",
    "libX11.so.6()(64bit)",
    "libXcursor.so.1()(64bit)",
    "libXi.so.6()(64bit)",
    "libwayland-client.so.0()(64bit)",
    "libxkbcommon-x11.so.0()(64bit)",
    "libxkbcommon.so.0()(64bit)",
    "xdg-utils",
];
/// What single things need: sharing a screen in Wayland, the codecs of graphics cards, and the
/// engine for games and players, which is loaded later.
const RECOMMENDS: &[&str] = &[
    "libXcomposite.so.1()(64bit)",
    "libXdamage.so.1()(64bit)",
    "libXext.so.6()(64bit)",
    "libXfixes.so.3()(64bit)",
    "libXrandr.so.2()(64bit)",
    "libasound.so.2()(64bit)",
    "libatk-1.0.so.0()(64bit)",
    "libatk-bridge-2.0.so.0()(64bit)",
    "libatspi.so.0()(64bit)",
    "libcairo.so.2()(64bit)",
    "libcups.so.2()(64bit)",
    "libdbus-1.so.3()(64bit)",
    "libexpat.so.1()(64bit)",
    "libgbm.so.1()(64bit)",
    "libglib-2.0.so.0()(64bit)",
    "libnspr4.so()(64bit)",
    "libnss3.so()(64bit)",
    "libpango-1.0.so.0()(64bit)",
    "libpipewire-0.3.so.0()(64bit)",
    "libudev.so.1()(64bit)",
    "libva-drm.so.2()(64bit)",
    "libva.so.2()(64bit)",
    "libxcb.so.1()(64bit)",
    "pipewire",
    "xdg-desktop-portal",
];

/// Makes the package. Needs `rpmbuild`.
///
/// # Errors
///
/// If something is missing or `rpmbuild` refuses it.
pub(crate) fn package(order: &Order) -> Result<PathBuf> {
    let work = tempfile::tempdir()?;
    let stage = work.path().join("stage");
    put_system(order, &stage)?;
    set_times(&stage)?;
    let spec = work.path().join("veyvox.spec");
    fs::write(&spec, spec_file(order.arch, &stage))?;

    let made = work.path().join("made");
    let mut rpmbuild = Command::new("rpmbuild");
    rpmbuild
        .args(["-bb", "--quiet", "--target", spelled(Kind::Rpm, order.arch)])
        .env("SOURCE_DATE_EPOCH", staging::time()?.to_string())
        .arg(define("_topdir", &work.path().join("build")))
        .arg(define("_rpmdir", &made))
        .arg("--define=_rpmfilename veyvox.rpm")
        .arg(&spec);
    run(&mut rpmbuild)?;

    let file = out(order, Kind::Rpm)?;
    fs::copy(made.join("veyvox.rpm"), &file).context("rpmbuild made no package")?;
    Ok(file)
}

fn define(name: &str, folder: &Path) -> String {
    format!("--define={name} {}", folder.display())
}

/// The programs come from cargo already without what is only for debugging, so nothing here
/// may change them again.
fn spec_file(arch: Arch, stage: &Path) -> String {
    let list = |name: &str, all: &[&str]| -> String {
        let lines: Vec<_> = all.iter().map(|it| format!("{name}: {it}")).collect();
        lines.join("\n")
    };
    format!(
        "%global debug_package %{{nil}}\n\
         %global __os_install_post %{{nil}}\n\
         %global _build_id_links none\n\
         %global __requires_exclude ^libcef[.]so\n\
         %global _binary_payload w19T0.xzdio\n\
         %global use_source_date_epoch_as_buildtime 1\n\
         %global clamp_mtime_to_source_date_epoch 1\n\
         %global _buildhost localhost\n\
         \n\
         Name: veyvox\n\
         Version: {version}\n\
         Release: 1\n\
         Summary: {SUMMARY}\n\
         License: AGPL-3.0-only\n\
         URL: {HOMEPAGE}\n\
         ExclusiveArch: {arch}\n\
         {requires}\n\
         {recommends}\n\
         \n\
         %description\n\
         {DESCRIPTION}\n\
         \n\
         %install\n\
         mkdir -p \"%{{buildroot}}\"\n\
         cp -a \"{stage}/.\" \"%{{buildroot}}/\"\n\
         \n\
         %files\n\
         %defattr(-,root,root,-)\n\
         /opt/Veyvox\n\
         /usr/bin/veyvox\n\
         /usr/share/applications/{ID}.desktop\n\
         /usr/share/icons/hicolor/*/apps/veyvox.png\n",
        version = sortable(VERSION),
        arch = spelled(Kind::Rpm, arch),
        requires = list("Requires", REQUIRES),
        recommends = list("Recommends", RECOMMENDS),
        stage = stage.display(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_names_the_version_the_architecture_and_what_is_opened_later() {
        let spec = spec_file(Arch::Arm64, Path::new("/work/stage"));

        for line in [
            "Name: veyvox",
            "ExclusiveArch: aarch64",
            "Requires: libxkbcommon-x11.so.0()(64bit)",
            "Recommends: pipewire",
            "cp -a \"/work/stage/.\" \"%{buildroot}/\"",
            "%global debug_package %{nil}",
        ] {
            assert!(spec.lines().any(|it| it == line), "{line}");
        }
        assert!(spec.contains(&format!("\nVersion: {}\n", sortable(VERSION))));
        // A dash ends the version of an .rpm.
        assert!(!sortable(VERSION).contains('-'));
    }
}
