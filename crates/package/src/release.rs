//! Which version a package has, and what its file is called.

use std::{fmt, str::FromStr};

use anyhow::{Context as _, Result, bail};
use veyvox_update::{Arch, Kind, System, Version};

/// The version of the whole workspace.
pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Where people find the app.
pub(crate) const HOMEPAGE: &str = "https://github.com/bernardokcosta/veyvox";
/// What a stable version has instead of the number of a beta, which is the largest number
/// that Windows can write there: it is newer than all of its betas.
const STABLE: u32 = u16::MAX as u32;

/// What a release has, in the order of a list of its files.
pub(crate) const PACKAGES: [(System, Arch, Kind); 16] = [
    (System::Windows, Arch::X64, Kind::Setup),
    (System::Windows, Arch::Arm64, Kind::Setup),
    (System::Macos, Arch::X64, Kind::Dmg),
    (System::Macos, Arch::Arm64, Kind::Dmg),
    (System::Linux, Arch::X64, Kind::AppImage),
    (System::Linux, Arch::X64, Kind::Deb),
    (System::Linux, Arch::X64, Kind::Rpm),
    (System::Linux, Arch::Arm64, Kind::AppImage),
    (System::Linux, Arch::Arm64, Kind::Deb),
    (System::Linux, Arch::Arm64, Kind::Rpm),
    (System::Windows, Arch::X64, Kind::Engine),
    (System::Windows, Arch::Arm64, Kind::Engine),
    (System::Macos, Arch::X64, Kind::Engine),
    (System::Macos, Arch::Arm64, Kind::Engine),
    (System::Linux, Arch::X64, Kind::Engine),
    (System::Linux, Arch::Arm64, Kind::Engine),
];

/// The name of a package: what installed apps and the pages with downloads look for. The
/// architecture is spelled as the people who use such packages expect it.
pub(crate) fn file_name(version: &str, system: System, kind: Kind, arch: Arch) -> String {
    let ending = match kind {
        Kind::Setup => "exe",
        Kind::Dmg => "dmg",
        Kind::AppImage => "AppImage",
        Kind::Deb => "deb",
        Kind::Rpm => "rpm",
        Kind::Engine => "engine.tar.xz",
    };
    let system = match system {
        System::Windows => "win",
        System::Macos => "mac",
        System::Linux => "linux",
    };
    format!("Veyvox-{version}-{system}-{}.{ending}", spelled(kind, arch))
}

/// How packages of this kind call the architecture.
pub(crate) const fn spelled(kind: Kind, arch: Arch) -> &'static str {
    match (kind, arch) {
        (Kind::Deb, Arch::X64) => "amd64",
        (Kind::AppImage | Kind::Rpm, Arch::X64) => "x86_64",
        (Kind::Rpm, Arch::Arm64) => "aarch64",
        (Kind::Setup | Kind::Dmg | Kind::Engine, Arch::X64) => "x64",
        (_, Arch::Arm64) => "arm64",
    }
}

/// The version for .deb and .rpm: with `~` a beta is older than what it becomes.
pub(crate) fn sortable(version: &str) -> String {
    version.replace('-', "~")
}

/// The version as four numbers, which is all that Windows knows.
///
/// # Errors
///
/// If it is not one of ours.
pub(crate) fn numbers(version: &str) -> Result<[u32; 4]> {
    Version::from_str(version).context("the version")?;
    let (numbers, beta) = match version.split_once("-beta-") {
        Some((numbers, beta)) => (numbers, beta.parse()?),
        None => (version, STABLE),
    };
    let numbers: Vec<u32> = numbers
        .split('.')
        .map(str::parse)
        .collect::<Result<_, _>>()?;
    match numbers[..] {
        [major, minor, patch] => Ok([major, minor, patch, beta]),
        _ => bail!("a version has three numbers"),
    }
}

/// The architecture as it is written on the command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Named(pub(crate) Arch);

impl FromStr for Named {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> Result<Self> {
        match text {
            "x64" => Ok(Self(Arch::X64)),
            "arm64" => Ok(Self(Arch::Arm64)),
            _ => bail!("the architecture is x64 or arm64, not {text}"),
        }
    }
}

impl fmt::Display for Named {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self.0 {
            Arch::X64 => "x64",
            Arch::Arm64 => "arm64",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_have_the_names_that_installed_apps_look_for() {
        let names = PACKAGES.map(|(system, arch, kind)| file_name("1.2.3", system, kind, arch));

        // The page with the downloads has the same list of packages in its tests.
        let packages = include_str!("../tests/names.txt").lines();
        let engines = [
            "Veyvox-1.2.3-win-x64.engine.tar.xz",
            "Veyvox-1.2.3-win-arm64.engine.tar.xz",
            "Veyvox-1.2.3-mac-x64.engine.tar.xz",
            "Veyvox-1.2.3-mac-arm64.engine.tar.xz",
            "Veyvox-1.2.3-linux-x64.engine.tar.xz",
            "Veyvox-1.2.3-linux-arm64.engine.tar.xz",
        ];
        let wanted: Vec<&str> = packages.chain(engines).collect();
        assert_eq!(names.as_slice(), wanted);
    }

    #[test]
    fn a_beta_is_older_than_what_it_becomes() {
        // The packages of Electron wrote it like this too.
        assert_eq!(sortable("1.19.0-beta-2"), "1.19.0~beta~2");
        assert_eq!(numbers("1.19.0-beta-2").unwrap(), [1, 19, 0, 2]);
        assert!(numbers("1.19.0-beta-2").unwrap() < numbers("1.19.0").unwrap());
    }

    #[test]
    fn the_version_of_the_workspace_can_be_released() {
        assert!(numbers(VERSION).is_ok());
        assert!(numbers("1.2").is_err());
        assert!(numbers("1.2.3-rc-1").is_err());
    }
}
