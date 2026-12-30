//! The lists that installed apps read to find a newer version: the signed one of this app,
//! and those of the app of Electron, which moves over to this one with them.

use std::{fmt::Write as _, fs, path::Path};

use anyhow::{Context as _, Result};
use base64::{Engine as _, prelude::BASE64_STANDARD};
use sha2::{Digest as _, Sha512};
use veyvox_update::{Arch, Digest, Kind, MANIFEST, Manifest, Package, SIGNATURE, Signer, System};

use crate::release::{PACKAGES, VERSION, file_name};

/// The name of a list, its system, and what is in it.
type Feed = (&'static str, System, &'static [(Kind, Arch)]);

/// What the app of Electron asks for on each system, and what it can install there. The
/// first is the one for apps that only know of one. There was no .rpm.
const FEEDS: [Feed; 4] = [
    (
        "latest.yml",
        System::Windows,
        &[(Kind::Setup, Arch::X64), (Kind::Setup, Arch::Arm64)],
    ),
    (
        "latest-mac.yml",
        System::Macos,
        &[(Kind::Dmg, Arch::X64), (Kind::Dmg, Arch::Arm64)],
    ),
    (
        "latest-linux.yml",
        System::Linux,
        &[(Kind::AppImage, Arch::X64), (Kind::Deb, Arch::X64)],
    ),
    (
        "latest-linux-arm64.yml",
        System::Linux,
        &[(Kind::AppImage, Arch::Arm64), (Kind::Deb, Arch::Arm64)],
    ),
];

struct Entry {
    name: String,
    size: u64,
    sha512: String,
}

/// Writes the lists for the app of Electron beside the packages of a release, all of which
/// have to be there.
///
/// # Errors
///
/// If a package is missing or a list cannot be written.
pub(crate) fn write_feeds(folder: &Path) -> Result<()> {
    for (list, system, packages) in FEEDS {
        let entries = packages
            .iter()
            .map(|(kind, arch)| {
                let name = file_name(VERSION, system, *kind, *arch);
                let bytes = read(folder, &name)?;
                Ok(Entry {
                    size: bytes.len() as u64,
                    sha512: BASE64_STANDARD.encode(Sha512::digest(&bytes)),
                    name,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        fs::write(folder.join(list), feed(VERSION, &entries))?;
    }
    Ok(())
}

/// Names, numbers and base64 need no quotes in YAML, and a version in them cannot be taken
/// for a number.
fn feed(version: &str, entries: &[Entry]) -> String {
    let mut text = format!("version: '{version}'\nfiles:\n");
    for Entry { name, size, sha512 } in entries {
        _ = writeln!(
            text,
            "  - url: {name}\n    sha512: {sha512}\n    size: {size}"
        );
    }
    if let Some(Entry { name, sha512, .. }) = entries.first() {
        _ = writeln!(text, "path: {name}\nsha512: {sha512}");
    }
    text
}

/// Writes the signed list of all packages of a release beside them.
///
/// # Errors
///
/// If a package is missing or the lists cannot be written.
pub(crate) fn sign(folder: &Path, signer: &Signer) -> Result<()> {
    let packages = PACKAGES
        .iter()
        .map(|&(system, arch, kind)| {
            let name = file_name(VERSION, system, kind, arch);
            let bytes = read(folder, &name)?;
            Ok(Package {
                system,
                arch,
                kind,
                size: bytes.len() as u64,
                sha256: Digest::of(&bytes),
                name,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let list = serde_json::to_vec_pretty(&Manifest {
        version: VERSION.parse()?,
        packages,
    })?;
    fs::write(folder.join(SIGNATURE), signer.sign(&list) + "\n")?;
    fs::write(folder.join(MANIFEST), list)?;
    Ok(())
}

fn read(folder: &Path, name: &str) -> Result<Vec<u8>> {
    fs::read(folder.join(name)).with_context(|| format!("the release has no {name}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release() -> tempfile::TempDir {
        let folder = tempfile::tempdir().unwrap();
        for (system, arch, kind) in PACKAGES {
            let name = file_name(VERSION, system, kind, arch);
            fs::write(folder.path().join(&name), &name).unwrap();
        }
        folder
    }

    #[test]
    fn the_app_of_electron_finds_the_package_of_its_system() {
        let folder = release();

        write_feeds(folder.path()).unwrap();

        let list = fs::read_to_string(folder.path().join("latest-linux.yml")).unwrap();
        let image = format!("Veyvox-{VERSION}-linux-x86_64.AppImage");
        assert!(list.starts_with(&format!("version: '{VERSION}'\nfiles:\n  - url: {image}\n")));
        assert!(list.contains(&format!("\npath: {image}\nsha512: ")));
        assert!(list.contains("-linux-amd64.deb\n") && !list.contains(".rpm"));
        assert!(list.contains(&format!("    size: {}\n", image.len())));
        for (name, _, packages) in FEEDS {
            let list = fs::read_to_string(folder.path().join(name)).unwrap();
            assert_eq!(list.matches("  - url: ").count(), packages.len());
        }
    }

    #[test]
    fn a_list_has_the_digest_of_the_bytes() {
        let folder = release();
        let setup = file_name(VERSION, System::Windows, Kind::Setup, Arch::X64);
        fs::write(folder.path().join(setup), "abc").unwrap();

        write_feeds(folder.path()).unwrap();

        let list = fs::read_to_string(folder.path().join("latest.yml")).unwrap();
        let sha512 = "3a81oZNherrMQXNJriBBMRLm+k6JqX6iCp7u5ktV05ohkpkqJ0/BqDa6PCOj/uu9\
                      RU1EI2Q86A4qmslPpUyknw==";
        assert_eq!(list.matches(&format!("sha512: {sha512}\n")).count(), 2);
    }

    #[test]
    fn the_signed_list_has_every_package_and_opens_with_the_key() {
        let folder = release();
        let signer = Signer::generate().unwrap();

        sign(folder.path(), &signer).unwrap();

        let list = fs::read(folder.path().join(MANIFEST)).unwrap();
        let signature = fs::read_to_string(folder.path().join(SIGNATURE)).unwrap();
        let manifest = Manifest::open(&signer.key(), &list, &signature).unwrap();
        assert_eq!(manifest.version.to_string(), VERSION);
        assert_eq!(manifest.packages.len(), PACKAGES.len());
        let rpm = manifest.package(System::Linux, Arch::Arm64, Kind::Rpm);
        let rpm = rpm.unwrap();
        assert_eq!(rpm.sha256, Digest::of(rpm.name.as_bytes()));
        assert_eq!(rpm.size, rpm.name.len() as u64);
    }

    #[test]
    fn a_release_without_one_of_its_packages_gets_no_list() {
        let folder = release();
        let missing = file_name(VERSION, System::Linux, Kind::Rpm, Arch::Arm64);
        fs::remove_file(folder.path().join(missing)).unwrap();

        assert!(sign(folder.path(), &Signer::generate().unwrap()).is_err());
        assert!(!folder.path().join(MANIFEST).exists());
    }
}
