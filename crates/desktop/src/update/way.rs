//! How this copy of the app came onto the computer, and with it who can replace it.

use std::{
    env,
    path::{Path, PathBuf},
};

use veyvox_ui::UpdateWay;
use veyvox_update::{Arch, Kind, Manifest, Package, System, Version};

/// What the setup for Windows puts beside the program. A program without it was copied or
/// built here, and a setup would install another one.
const UNINSTALLER: &str = "Uninstall Veyvox.exe";

/// What tells how the app was installed.
#[derive(Debug, Clone, Default)]
pub(super) struct Traces {
    /// Where the program is.
    pub(super) program: Option<PathBuf>,
    /// Whether Flatpak runs it.
    pub(super) is_sandboxed: bool,
    /// The file that an `AppImage` says it is, and where it shows what is in it.
    pub(super) app_image: Option<PathBuf>,
    pub(super) app_folder: Option<PathBuf>,
}

impl Traces {
    /// Those of this process.
    pub(super) fn here() -> Self {
        let path = |name| env::var_os(name).map(PathBuf::from);
        Self {
            program: env::current_exe().ok(),
            is_sandboxed: env::var_os("FLATPAK_ID").is_some_and(|id| !id.is_empty()),
            app_image: path("APPIMAGE"),
            app_folder: path("APPDIR"),
        }
    }
}

/// Something that the app can replace itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Place {
    /// What the setup for Windows installed.
    Setup,
    /// This file.
    AppImage(PathBuf),
}

impl Place {
    /// `None` if somebody else has to do it: a `.deb` belongs to the package manager, and
    /// macOS takes no new version of an app that Apple does not know. Once the app is signed
    /// with a Developer ID, its place on a Mac belongs here.
    pub(super) fn find(system: System, traces: &Traces) -> Option<Self> {
        let program = traces.program.as_deref()?;
        match system {
            System::Windows => program
                .with_file_name(UNINSTALLER)
                .is_file()
                .then_some(Self::Setup),
            System::Linux => {
                let file = traces.app_image.as_deref()?;
                // A program that an AppImage starts hears of that AppImage too.
                let is_own = program.starts_with(traces.app_folder.as_deref()?);
                (is_own && can_be_replaced(file)).then(|| Self::AppImage(file.to_owned()))
            }
            System::Macos => None,
        }
    }

    const fn kind(&self) -> Kind {
        match self {
            Self::Setup => Kind::Setup,
            Self::AppImage(_) => Kind::AppImage,
        }
    }
}

/// Whether the folder takes a new file: that decides, and not whether the old one can be
/// written to.
fn can_be_replaced(file: &Path) -> bool {
    file.is_absolute()
        && file.is_file()
        && file
            .parent()
            .is_some_and(|folder| tempfile::tempfile_in(folder).is_ok())
}

/// Who takes care of new versions. Without a key nothing can be trusted that is loaded, so
/// nothing is.
pub(super) const fn way(traces: &Traces, place: Option<&Place>, has_key: bool) -> UpdateWay {
    if traces.is_sandboxed {
        UpdateWay::Elsewhere
    } else if has_key && place.is_some() {
        UpdateWay::Own
    } else {
        UpdateWay::ByHand
    }
}

/// What the newest release means for this app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Offer {
    /// It has this version, or a later one.
    Nothing,
    /// Somebody has to load this one.
    ByHand(Version),
    /// The app can install this.
    Package(Version, Package),
}

/// Whether a version is one to have after `own`. Never an older one, so that nobody can
/// bring back a mistake that was corrected. Only who has a beta gets another one.
pub(super) fn is_newer(version: Version, own: Version) -> bool {
    version > own && (own.is_beta() || !version.is_beta())
}

/// What a list that can be trusted has for this app.
pub(super) fn offer(
    list: &Manifest,
    own: Version,
    place: Option<&Place>,
    computer: Option<(System, Arch)>,
) -> Offer {
    if !is_newer(list.version, own) {
        return Offer::Nothing;
    }
    let package = place
        .zip(computer)
        .and_then(|(place, (system, arch))| list.package(system, arch, place.kind()));
    match package {
        Some(package) => Offer::Package(list.version, package.clone()),
        // There is a page with more than the list.
        None => Offer::ByHand(list.version),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use rstest::rstest;
    use veyvox_update::Digest;

    use super::*;

    const HERE: Option<(System, Arch)> = Some((System::Windows, Arch::X64));

    fn version(text: &str) -> Version {
        text.parse().unwrap()
    }

    fn list(newest: &str) -> Manifest {
        Manifest {
            version: version(newest),
            packages: vec![Package {
                system: System::Windows,
                arch: Arch::X64,
                kind: Kind::Setup,
                name: "setup.exe".to_owned(),
                size: 3,
                sha256: Digest::of(b"abc"),
            }],
        }
    }

    #[rstest]
    #[case::the_next("1.19.0", "1.20.0", true)]
    #[case::the_same("1.19.0", "1.19.0", false)]
    #[case::an_older_one("1.19.0", "1.18.3", false)]
    #[case::a_beta("1.19.0", "1.20.0-beta-1", false)]
    #[case::what_the_beta_became("1.19.0-beta-2", "1.19.0", true)]
    #[case::the_next_beta("1.19.0-beta-2", "1.19.0-beta-3", true)]
    #[case::the_beta_before("1.19.0-beta-3", "1.19.0-beta-2", false)]
    #[case::the_version_before_the_beta("1.19.0-beta-2", "1.18.3", false)]
    fn only_a_newer_version_is_offered_and_a_beta_only_to_a_beta(
        #[case] own: &str,
        #[case] newest: &str,
        #[case] is_offered: bool,
    ) {
        let found = offer(&list(newest), version(own), Some(&Place::Setup), HERE);
        assert_eq!(found != Offer::Nothing, is_offered);
    }

    #[test]
    fn the_package_is_the_one_for_this_computer() {
        let list = list("2.0.0");
        let offered = |place, computer| offer(&list, version("1.0.0"), place, computer);
        let package = Offer::Package(list.version, list.packages[0].clone());
        let by_hand = Offer::ByHand(list.version);

        assert_eq!(offered(Some(&Place::Setup), HERE), package);
        let other = Some((System::Windows, Arch::Arm64));
        assert_eq!(offered(Some(&Place::Setup), other), by_hand);
        assert_eq!(offered(Some(&Place::Setup), None), by_hand);
        assert_eq!(offered(None, HERE), by_hand);
    }

    #[test]
    fn a_setup_replaces_only_what_a_setup_installed() {
        let folder = tempfile::tempdir().unwrap();
        let traces = Traces {
            program: Some(folder.path().join("Veyvox.exe")),
            ..Traces::default()
        };
        assert_eq!(Place::find(System::Windows, &traces), None);

        fs::write(folder.path().join(UNINSTALLER), "").unwrap();
        let found = Place::find(System::Windows, &traces);
        assert_eq!(found, Some(Place::Setup));
        assert_eq!(way(&traces, found.as_ref(), true), UpdateWay::Own);
        assert_eq!(way(&traces, found.as_ref(), false), UpdateWay::ByHand);
    }

    #[test]
    fn an_app_image_replaces_itself_and_no_other() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("Veyvox.AppImage");
        fs::write(&file, "").unwrap();
        let mount = folder.path().join("mount");
        let traces = Traces {
            program: Some(mount.join("usr/bin/veyvox")),
            app_image: Some(file.clone()),
            app_folder: Some(mount),
            is_sandboxed: false,
        };
        let find = |traces: &Traces| Place::find(System::Linux, traces);
        assert_eq!(find(&traces), Some(Place::AppImage(file)));

        let from_another = Traces {
            program: Some(PathBuf::from("/usr/bin/veyvox")),
            ..traces.clone()
        };
        assert_eq!(find(&from_another), None);
        let gone = Traces {
            app_image: Some(folder.path().join("nowhere/Veyvox.AppImage")),
            ..traces
        };
        assert_eq!(find(&gone), None);
    }

    #[test]
    fn packages_and_macos_leave_it_to_others() {
        let traces = Traces {
            program: Some(PathBuf::from("/usr/bin/veyvox")),
            ..Traces::default()
        };
        assert_eq!(Place::find(System::Linux, &traces), None);
        assert_eq!(Place::find(System::Macos, &traces), None);
        assert_eq!(way(&traces, None, true), UpdateWay::ByHand);

        let sandboxed = Traces {
            is_sandboxed: true,
            ..traces
        };
        let place = Some(&Place::Setup);
        assert_eq!(way(&sandboxed, place, true), UpdateWay::Elsewhere);
    }
}
