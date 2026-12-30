//! The list of the packages of a release.

use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::{Forged, Key, Version};

/// What a release has for whom.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// What all of them install.
    pub version: Version,
    /// Every package.
    pub packages: Vec<Package>,
}

/// One file of a release that installs the app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Package {
    /// Where it runs.
    pub system: System,
    /// On which processors.
    pub arch: Arch,
    /// How it installs the app.
    pub kind: Kind,
    /// The name of the file in the release. Never a path.
    pub name: String,
    /// Its bytes.
    pub size: u64,
    /// What they come to.
    pub sha256: Digest,
}

/// A system that the app is made for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[expect(missing_docs, reason = "the names say it")]
pub enum System {
    Windows,
    Linux,
    Macos,
}

/// A kind of processor that the app is made for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[expect(missing_docs, reason = "the names say it")]
pub enum Arch {
    X64,
    Arm64,
}

/// How a package installs the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// The installer for Windows.
    Setup,
    /// The app in one file, which is replaced as a whole.
    AppImage,
    /// For Debian and what comes from it.
    Deb,
    /// For Fedora and what comes from it.
    Rpm,
    /// The disk image for macOS.
    Dmg,
    /// No app, but what it loads when somebody opens a game for the first time: Chromium.
    Engine,
}

impl System {
    /// The one this was built for, if it is one the app is made for.
    #[must_use]
    pub const fn here() -> Option<Self> {
        if cfg!(windows) {
            Some(Self::Windows)
        } else if cfg!(target_os = "linux") {
            Some(Self::Linux)
        } else if cfg!(target_os = "macos") {
            Some(Self::Macos)
        } else {
            None
        }
    }
}

impl Arch {
    /// The one this was built for, if it is one the app is made for.
    #[must_use]
    pub const fn here() -> Option<Self> {
        if cfg!(target_arch = "x86_64") {
            Some(Self::X64)
        } else if cfg!(target_arch = "aarch64") {
            Some(Self::Arm64)
        } else {
            None
        }
    }
}

impl Manifest {
    /// Reads the list of a release.
    ///
    /// # Errors
    ///
    /// [`Forged`] if the signature is not by the owner of the key, or if what they signed
    /// is no list, or has names that are paths.
    pub fn open(key: &Key, list: &[u8], signature: &str) -> Result<Self, Forged> {
        key.check(list, signature)?;
        let list: Self = serde_json::from_slice(list).map_err(|_| Forged::List)?;
        if list.packages.iter().all(|it| is_plain(&it.name)) {
            Ok(list)
        } else {
            Err(Forged::List)
        }
    }

    /// The package of a kind for one computer.
    #[must_use]
    pub fn package(&self, system: System, arch: Arch, kind: Kind) -> Option<&Package> {
        self.packages
            .iter()
            .find(|it| (it.system, it.arch, it.kind) == (system, arch, kind))
    }
}

/// Whether a file of this name can be nowhere but in the folder it is put in, on every
/// system. Releases have no other names.
fn is_plain(name: &str) -> bool {
    const LONGEST: usize = 128;
    let is_fine = |letter: char| letter.is_ascii_alphanumeric() || "-_.+".contains(letter);
    (1..=LONGEST).contains(&name.len()) && !name.starts_with('.') && name.chars().all(is_fine)
}

/// The SHA-256 of a file.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Digest([u8; 32]);

impl Digest {
    /// That of bytes.
    #[must_use]
    pub fn of(bytes: &[u8]) -> Self {
        Self(Sha256::digest(bytes).into())
    }
}

impl From<[u8; 32]> for Digest {
    fn from(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }
}

impl fmt::Display for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl fmt::Debug for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl FromStr for Digest {
    type Err = &'static str;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        const PROBLEM: &str = "a SHA-256 has 64 digits, in lower case";

        let (pairs, rest) = text.as_bytes().as_chunks::<2>();
        let mut bytes = [0; 32];
        if pairs.len() != bytes.len() || !rest.is_empty() {
            return Err(PROBLEM);
        }
        for (byte, [high, low]) in bytes.iter_mut().zip(pairs) {
            *byte = digit(*high).ok_or(PROBLEM)? << 4 | digit(*low).ok_or(PROBLEM)?;
        }
        Ok(Self(bytes))
    }
}

const fn digit(letter: u8) -> Option<u8> {
    match letter {
        b'0'..=b'9' => Some(letter - b'0'),
        b'a'..=b'f' => Some(letter - b'a' + 10),
        _ => None,
    }
}

impl TryFrom<String> for Digest {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<Digest> for String {
    fn from(digest: Digest) -> Self {
        digest.to_string()
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::Signer;

    const LIST: &str = r#"{
        "version": "1.19.0-beta-3",
        "packages": [{
            "system": "windows", "arch": "x64", "kind": "setup",
            "name": "Veyvox-1.19.0-beta-3-win-x64.exe", "size": 3,
            "sha256": "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        }]
    }"#;

    #[test]
    fn a_signed_list_says_what_there_is_for_whom() {
        let signer = Signer::generate().unwrap();
        let signature = signer.sign(LIST.as_bytes());

        let list = Manifest::open(&signer.key(), LIST.as_bytes(), &signature).unwrap();

        assert_eq!(list.version, "1.19.0-beta-3".parse().unwrap());
        let package = list
            .package(System::Windows, Arch::X64, Kind::Setup)
            .unwrap();
        assert_eq!(package.sha256, Digest::of(b"abc"));
        assert_eq!(
            list.package(System::Windows, Arch::Arm64, Kind::Setup),
            None
        );
    }

    #[test]
    fn a_list_that_was_changed_is_refused() {
        let signer = Signer::generate().unwrap();
        let signature = signer.sign(LIST.as_bytes());
        let changed = LIST.replace("beta-3", "beta-4");

        let opened = Manifest::open(&signer.key(), changed.as_bytes(), &signature);

        assert_eq!(opened, Err(Forged::Signature));
    }

    #[rstest]
    #[case::nothing("")]
    #[case::the_folder_above("..")]
    #[case::a_path("../veyvox.exe")]
    #[case::a_path_of_windows("..\\\\veyvox.exe")]
    #[case::a_drive("C:veyvox.exe")]
    #[case::hidden(".veyvox")]
    fn a_name_that_leads_elsewhere_is_refused_with_the_whole_list(#[case] name: &str) {
        let signer = Signer::generate().unwrap();
        let list = LIST.replace("Veyvox-1.19.0-beta-3-win-x64.exe", name);
        let signature = signer.sign(list.as_bytes());

        let opened = Manifest::open(&signer.key(), list.as_bytes(), &signature);

        assert_eq!(opened, Err(Forged::List));
    }

    #[test]
    fn a_list_goes_back_to_what_it_was() {
        let list: Manifest = serde_json::from_str(LIST).unwrap();
        let written = serde_json::to_string(&list).unwrap();
        assert_eq!(serde_json::from_str::<Manifest>(&written).unwrap(), list);
    }

    #[test]
    fn a_digest_has_one_way_to_be_written() {
        let digest = Digest::of(b"abc").to_string();
        assert_eq!(digest.parse(), Ok(Digest::of(b"abc")));
        assert!(digest.to_uppercase().parse::<Digest>().is_err());
        assert!(digest[1..].parse::<Digest>().is_err());
        assert!(format!("{digest}0").parse::<Digest>().is_err());
    }
}
