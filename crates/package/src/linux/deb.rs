//! The package for Debian, Ubuntu and what comes from them.

use std::{path::PathBuf, process::Command};

use anyhow::Result;
use veyvox_update::{Arch, Kind};

use super::{DESCRIPTION, SUMMARY, out, put_system, set_times};
use crate::{
    release::{HOMEPAGE, VERSION, sortable, spelled},
    run::run,
    staging::{self, Access, Order},
};

const MAINTAINER: &str = "bernardokcosta <bernardokcosta@users.noreply.github.com>";
/// What the programs are linked with or open while they run. The version of `libc6` is the
/// one of what they are built on, see `release.yml`.
const DEPENDS: &[&str] = &[
    "libc6 (>= 2.35)",
    "libgcc-s1",
    "libstdc++6",
    "libasound2 | libasound2t64",
    "libdrm2",
    "libegl1",
    "libfontconfig1",
    "libfreetype6",
    "libgbm1",
    "libgl1",
    "libwayland-client0",
    "libx11-6",
    "libx11-xcb1",
    "libxcursor1",
    "libxi6",
    "libxkbcommon-x11-0",
    "libxkbcommon0",
    "xdg-utils",
];
/// What single things need: sharing a screen in Wayland, the codecs of graphics cards, and the
/// engine for games and players, which is loaded later.
const RECOMMENDS: &[&str] = &[
    "libatk-bridge2.0-0 | libatk-bridge2.0-0t64",
    "libatk1.0-0 | libatk1.0-0t64",
    "libatspi2.0-0 | libatspi2.0-0t64",
    "libcairo2",
    "libcups2 | libcups2t64",
    "libdbus-1-3",
    "libexpat1",
    "libglib2.0-0 | libglib2.0-0t64",
    "libnspr4",
    "libnss3",
    "libpango-1.0-0",
    "libpipewire-0.3-0 | libpipewire-0.3-0t64",
    "libudev1",
    "libva-drm2",
    "libva2",
    "libxcb1",
    "libxcomposite1",
    "libxdamage1",
    "libxext6",
    "libxfixes3",
    "libxrandr2",
    "pipewire",
    "xdg-desktop-portal",
];

/// Until 1.19.0-beta-2, `/usr/bin/veyvox` was a link that `update-alternatives` managed. The
/// script that removes that package takes it away after the files of this one are there.
const AFTER_INSTALL: &str = r#"#!/bin/sh
set -e

if [ "$1" = configure ]; then
    if [ "$(readlink /usr/bin/veyvox 2>/dev/null)" != /opt/Veyvox/veyvox ]; then
        ln -sf /opt/Veyvox/veyvox /usr/bin/veyvox
    fi
fi
"#;

/// Makes the package. Needs `dpkg-deb`.
///
/// # Errors
///
/// If something is missing or `dpkg-deb` refuses it.
pub(crate) fn package(order: &Order) -> Result<PathBuf> {
    let work = tempfile::tempdir()?;
    let root = work.path().join("root");
    put_system(order, &root)?;
    let size = staging::kilobytes(&root)?;
    staging::write(
        &root.join("usr/share/doc/veyvox/copyright"),
        copyright(),
        Access::Read,
    )?;
    staging::write(
        &root.join("DEBIAN/control"),
        control(order.arch, size),
        Access::Read,
    )?;
    staging::write(&root.join("DEBIAN/postinst"), AFTER_INSTALL, Access::Run)?;
    set_times(&root)?;

    let file = out(order, Kind::Deb)?;
    let mut dpkg = Command::new("dpkg-deb");
    dpkg.args(["--root-owner-group", "-Zxz", "--build"])
        .env("SOURCE_DATE_EPOCH", staging::time()?.to_string())
        .args([&root, &file]);
    run(&mut dpkg)?;
    Ok(file)
}

fn control(arch: Arch, kilobytes: u64) -> String {
    format!(
        "Package: veyvox\n\
         Version: {version}\n\
         Architecture: {arch}\n\
         Maintainer: {MAINTAINER}\n\
         Installed-Size: {kilobytes}\n\
         Depends: {depends}\n\
         Recommends: {recommends}\n\
         Conflicts: backspace-fork\n\
         Replaces: backspace-fork\n\
         Provides: backspace-fork\n\
         Section: net\n\
         Priority: optional\n\
         Homepage: {HOMEPAGE}\n\
         Description: {SUMMARY}\n {description}\n",
        version = sortable(VERSION),
        arch = spelled(Kind::Deb, arch),
        depends = DEPENDS.join(", "),
        recommends = RECOMMENDS.join(", "),
        description = DESCRIPTION.replace('\n', "\n "),
    )
}

fn copyright() -> String {
    format!(
        "Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/\n\
         Upstream-Name: Veyvox\n\
         Source: {HOMEPAGE}\n\
         \n\
         Files: *\n\
         Copyright: the authors of Veyvox, see /opt/Veyvox/NOTICE.txt\n\
         License: AGPL-3.0-only\n \
         The whole text is in /opt/Veyvox/LICENSE.txt, and the licences of what others wrote\n \
         are in /opt/Veyvox/NOTICE.txt and /opt/Veyvox/LICENSE.webrtc.md.\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_takes_the_place_of_the_packages_before_it() {
        let control = control(Arch::X64, 12);

        for line in [
            "Package: veyvox",
            "Architecture: amd64",
            "Installed-Size: 12",
            "Conflicts: backspace-fork",
            "Replaces: backspace-fork",
            "Provides: backspace-fork",
        ] {
            assert!(control.lines().any(|it| it == line), "{line}");
        }
        assert!(control.contains(&format!("\nVersion: {}\n", sortable(VERSION))));
    }

    #[test]
    fn every_line_of_a_field_that_goes_on_starts_with_a_space() {
        for text in [control(Arch::Arm64, 1), copyright()] {
            assert!(text.ends_with('\n'));
            assert!(
                text.lines()
                    .all(|line| line.is_empty() || line.starts_with(' ') || line.contains(": ")),
                "{text}"
            );
        }
    }
}
