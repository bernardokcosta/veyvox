//! What building the packages needs from others: always the same version, and never one
//! byte that is not as it was when somebody looked at it.

use std::{
    fs::{self, File},
    io::Read as _,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context as _, Result, bail};
use bzip2::read::MultiBzDecoder;
use sha2::{Digest as _, Sha256};
use veyvox_update::{Arch, Digest, System};

use crate::run::{feed, run};

/// How much of a file is read at once.
const PART: usize = 1024 * 1024;

/// A file of somebody else, and what it has to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Download {
    url: &'static str,
    sha256: &'static str,
}

/// NSIS 3.12, which makes the installer for Windows.
pub(crate) const NSIS: Download = Download {
    url: "https://github.com/electron-userland/electron-builder-binaries/releases/download/nsis@1.2.1/nsis-bundle-3.12.tar.gz",
    sha256: "56997fdefe25e7928a1a68b4583d08b240b66cf660234053b20131a74cc082f4",
};
/// Where the compiler is in [`NSIS`].
pub(crate) const MAKENSIS: &str = "nsis-bundle/windows/makensis.exe";

/// The start of every `AppImage`: it needs nothing of the system, not even FUSE's library.
pub(crate) const fn runtime(arch: Arch) -> Download {
    match arch {
        Arch::X64 => Download {
            url: "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64",
            sha256: "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d",
        },
        Arch::Arm64 => Download {
            url: "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-aarch64",
            sha256: "00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444",
        },
    }
}

/// LLVM 23.1.8, and the folder in it. On Linux `vendor/webrtc-sys` needs a clang that is
/// newer than that of the distributions that the packages are built on.
pub(crate) const fn llvm(arch: Arch) -> (Download, &'static str) {
    match arch {
        Arch::X64 => (
            Download {
                url: "https://github.com/llvm/llvm-project/releases/download/llvmorg-23.1.8/LLVM-23.1.8-Linux-X64.tar.zst",
                sha256: "d14d3b1a4aa77813d489e79ea27c9dd8f9d560f6be416ece307dffaf8e3a4c0b",
            },
            "LLVM-23.1.8-Linux-X64",
        ),
        Arch::Arm64 => (
            Download {
                url: "https://github.com/llvm/llvm-project/releases/download/llvmorg-23.1.8/LLVM-23.1.8-Linux-ARM64.tar.zst",
                sha256: "788ba56506544d98bb5a29e59ac1c80055d879faeb5b1c6c74c199a39ad68f38",
            },
            "LLVM-23.1.8-Linux-ARM64",
        ),
    }
}
/// What is needed of [`llvm`], which has several gigabytes.
pub(crate) const LLVM_PARTS: [&str; 6] = [
    "bin/clang",
    "bin/clang++",
    "bin/clang-23",
    "bin/ld.lld",
    "bin/lld",
    "lib/clang",
];

/// The WebRTC that the crate `webrtc-sys-build` names in `WEBRTC_TAG`, and the
/// folder in it. That crate would download it itself, but without looking at what it got.
pub(crate) const fn webrtc(system: System, arch: Arch) -> (Download, &'static str) {
    match (system, arch) {
        (System::Windows, Arch::X64) => (
            Download {
                url: "https://github.com/livekit/rust-sdks/releases/download/webrtc-a6e4448/webrtc-win-x64-release.zip",
                sha256: "464c2aff2ff84f78e08c205a21cff82ef093a2532cf0bd800bb34347a0f0360c",
            },
            "win-x64-release",
        ),
        (System::Windows, Arch::Arm64) => (
            Download {
                url: "https://github.com/livekit/rust-sdks/releases/download/webrtc-a6e4448/webrtc-win-arm64-release.zip",
                sha256: "c261d5a05b6f9ae0daca9dcfd2e55cf64ea34a013f452c14f923c71c9120c030",
            },
            "win-arm64-release",
        ),
        (System::Linux, Arch::X64) => (
            Download {
                url: "https://github.com/livekit/rust-sdks/releases/download/webrtc-a6e4448/webrtc-linux-x64-release.zip",
                sha256: "f132b5744dc5b3d0a4a5cf5e06b8331a0a71fc955e73901cacb9f0ca027031fa",
            },
            "linux-x64-release",
        ),
        (System::Linux, Arch::Arm64) => (
            Download {
                url: "https://github.com/livekit/rust-sdks/releases/download/webrtc-a6e4448/webrtc-linux-arm64-release.zip",
                sha256: "a64d2f14e125e51ceb7a855527401df0d3fce21772c67e2aef95afff0caebdf3",
            },
            "linux-arm64-release",
        ),
        (System::Macos, Arch::X64) => (
            Download {
                url: "https://github.com/livekit/rust-sdks/releases/download/webrtc-a6e4448/webrtc-mac-x64-release.zip",
                sha256: "201fcf2792e0a76bb8a33d3d64f455fbb1984b1da48dadb3ae812352966f229a",
            },
            "mac-x64-release",
        ),
        (System::Macos, Arch::Arm64) => (
            Download {
                url: "https://github.com/livekit/rust-sdks/releases/download/webrtc-a6e4448/webrtc-mac-arm64-release.zip",
                sha256: "60a360bf5789ba95d3291b5f6686c4356cf64592f4bd41373ee59c6f45044546",
            },
            "mac-arm64-release",
        ),
    }
}

/// The same for Android.
pub(crate) const fn webrtc_for_android(arch: Arch) -> (Download, &'static str) {
    match arch {
        Arch::X64 => (
            Download {
                url: "https://github.com/livekit/rust-sdks/releases/download/webrtc-a6e4448/webrtc-android-x64-release.zip",
                sha256: "a505a123f1a78861c1294868355da4b1efce55b6d74630dfd0bc787c46d0b514",
            },
            "android-x64-release",
        ),
        Arch::Arm64 => (
            Download {
                url: "https://github.com/livekit/rust-sdks/releases/download/webrtc-a6e4448/webrtc-android-arm64-release.zip",
                sha256: "7641a3e48fc13462a6cf1411e4fba21563c47c0087bc4806df105f5c05786a80",
            },
            "android-arm64-release",
        ),
    }
}

/// Look for `WEBRTC_TAG` when this changes.
#[cfg(test)]
const WEBRTC_SYS_BUILD: &str = "0.3.22";

/// CEF, which is Chromium for other programs, and the folder in it. The version is that of
/// the crate `cef`, which would download it itself, but without looking at what it got.
/// Whoever takes a newer one changes [`veyvox_update::ENGINE`] too.
pub(crate) const fn cef(system: System, arch: Arch) -> (Download, &'static str) {
    match (system, arch) {
        (System::Windows, Arch::X64) => (
            Download {
                url: "https://cef-builds.spotifycdn.com/cef_binary_158.0.7%2Bg8900448%2Bchromium-158.0.8127.108_windows64_minimal.tar.bz2",
                sha256: "023833365c59078555fc083642083dfdd047213bc91f2fbf54074089bfc3e9af",
            },
            "cef_binary_158.0.7+g8900448+chromium-158.0.8127.108_windows64_minimal",
        ),
        (System::Windows, Arch::Arm64) => (
            Download {
                url: "https://cef-builds.spotifycdn.com/cef_binary_158.0.7%2Bg8900448%2Bchromium-158.0.8127.108_windowsarm64_minimal.tar.bz2",
                sha256: "ef8965a84d83c93cd8199dfab6e74f53e461695b4f5ec255dc02c99846988bbf",
            },
            "cef_binary_158.0.7+g8900448+chromium-158.0.8127.108_windowsarm64_minimal",
        ),
        (System::Linux, Arch::X64) => (
            Download {
                url: "https://cef-builds.spotifycdn.com/cef_binary_158.0.7%2Bg8900448%2Bchromium-158.0.8127.108_linux64_minimal.tar.bz2",
                sha256: "c3000d1c405d083ecc8607908a1c211a1ea069c208a129de32d1fdf462381085",
            },
            "cef_binary_158.0.7+g8900448+chromium-158.0.8127.108_linux64_minimal",
        ),
        (System::Linux, Arch::Arm64) => (
            Download {
                url: "https://cef-builds.spotifycdn.com/cef_binary_158.0.7%2Bg8900448%2Bchromium-158.0.8127.108_linuxarm64_minimal.tar.bz2",
                sha256: "db98ffce22dc76d5cadc4a5ca3df0b861a17515d597d05112c7966511352e405",
            },
            "cef_binary_158.0.7+g8900448+chromium-158.0.8127.108_linuxarm64_minimal",
        ),
        (System::Macos, Arch::X64) => (
            Download {
                url: "https://cef-builds.spotifycdn.com/cef_binary_158.0.7%2Bg8900448%2Bchromium-158.0.8127.108_macosx64_minimal.tar.bz2",
                sha256: "6f1e4bd48023e639dbdca3fa16beaffcefe2903fdace7cb45a1e5a0a7295acd8",
            },
            "cef_binary_158.0.7+g8900448+chromium-158.0.8127.108_macosx64_minimal",
        ),
        (System::Macos, Arch::Arm64) => (
            Download {
                url: "https://cef-builds.spotifycdn.com/cef_binary_158.0.7%2Bg8900448%2Bchromium-158.0.8127.108_macosarm64_minimal.tar.bz2",
                sha256: "45a375d112040bd5b1aa38df1dedb6152b5bc44fd5cf5ee5fca85a3050aa7647",
            },
            "cef_binary_158.0.7+g8900448+chromium-158.0.8127.108_macosarm64_minimal",
        ),
    }
}

impl Download {
    /// The name that the file has at the other end.
    fn name(&self) -> &'static str {
        self.url.rsplit('/').next().unwrap_or(self.url)
    }

    /// Gets the file into `folder`, unless it is there already.
    ///
    /// # Errors
    ///
    /// If it cannot be had, or is another one than it was.
    pub(crate) fn get(&self, folder: &Path) -> Result<PathBuf> {
        let file = folder.join(self.name());
        if !file.exists() {
            fs::create_dir_all(folder)?;
            let partial = file.with_extension("partial");
            eprintln!("Downloading {}", self.name());
            // Every system that builds packages has curl.
            let mut curl = Command::new("curl");
            curl.args(["--fail", "--silent", "--show-error", "--location"])
                .args(["--proto", "=https", "--retry", "3", "--output"])
                .arg(&partial)
                .arg(self.url);
            run(&mut curl)?;
            fs::rename(partial, &file)?;
        }
        self.check(&file)?;
        Ok(file)
    }

    fn check(&self, file: &Path) -> Result<()> {
        let found = digest(file)?.to_string();
        if found != self.sha256 {
            bail!(
                "{} has the SHA-256 {found} instead of {}",
                file.display(),
                self.sha256
            );
        }
        Ok(())
    }

    /// Gets an archive and unpacks it into a folder of its own below `folder`.
    ///
    /// # Errors
    ///
    /// If it cannot be had, or is another one than it was, or cannot be unpacked.
    pub(crate) fn unpack(&self, folder: &Path) -> Result<PathBuf> {
        self.unpack_only(folder, &[])
    }

    /// The same, but only these files and folders of it, or everything if there are none.
    ///
    /// # Errors
    ///
    /// As [`Self::unpack`].
    pub(crate) fn unpack_only(&self, folder: &Path, parts: &[String]) -> Result<PathBuf> {
        let archive = self.get(folder)?;
        let target = folder.join(self.sha256);
        if target.exists() {
            return Ok(target);
        }
        // Whatever stopped an earlier attempt left something else here.
        let partial = folder.join(format!("{}.partial", self.sha256));
        if partial.exists() {
            fs::remove_dir_all(&partial)?;
        }
        fs::create_dir_all(&partial)?;
        eprintln!("Unpacking {}", self.name());
        // The tar of Linux knows no zip, and that of the others does.
        let is_zip = archive.extension().is_some_and(|it| it == "zip");
        if is_zip && cfg!(target_os = "linux") {
            let mut unzip = Command::new("unzip");
            run(unzip.arg("-q").arg(&archive).arg("-d").arg(&partial))?;
        } else if archive.extension().is_some_and(|it| it == "bz2") {
            // The tar of Windows Server 2022 would wait for ever for another program.
            let mut tar = Command::new(tar());
            tar.args(["-xf", "-", "-C"]).arg(&partial).args(parts);
            feed(&mut tar, MultiBzDecoder::new(File::open(&archive)?))?;
        } else {
            let mut tar = Command::new(tar());
            let is_zstd = archive.extension().is_some_and(|it| it == "zst");
            if is_zstd && cfg!(target_os = "linux") {
                // Clang looks back further than zstd allows unless it is told so.
                tar.arg("--use-compress-program=zstd -d --long=30");
            }
            tar.arg("-xf").arg(&archive).arg("-C").arg(&partial);
            run(tar.args(parts))?;
        }
        fs::rename(&partial, &target)?;
        Ok(target)
    }
}

/// The SHA-256 of a file that can be larger than the memory.
pub(crate) fn digest(file: &Path) -> Result<Digest> {
    let mut reader = File::open(file).with_context(|| file.display().to_string())?;
    let mut hash = Sha256::new();
    let mut part = vec![0; PART];
    loop {
        let length = reader.read(&mut part)?;
        if length == 0 {
            return Ok(Digest::from(<[u8; 32]>::from(hash.finalize())));
        }
        hash.update(&part[..length]);
    }
}

/// The tar of Windows: another one that a shell brings takes `C:` for a computer.
fn tar() -> PathBuf {
    let of_windows = std::env::var_os("SystemRoot")
        .map(|root| Path::new(&root).join("System32").join("tar.exe"));
    of_windows.unwrap_or_else(|| "tar".into())
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use veyvox_update::ENGINE;

    use super::*;

    const SYSTEMS: [System; 3] = [System::Windows, System::Linux, System::Macos];

    #[test]
    fn everything_has_one_version_and_a_digest_that_can_match() {
        let all = SYSTEMS
            .iter()
            .flat_map(|system| [webrtc(*system, Arch::X64).0, webrtc(*system, Arch::Arm64).0])
            .chain([Arch::X64, Arch::Arm64].map(|arch| webrtc_for_android(arch).0))
            .chain([Arch::X64, Arch::Arm64].map(|arch| llvm(arch).0))
            .chain([NSIS, runtime(Arch::X64), runtime(Arch::Arm64)]);
        for download in all {
            assert!(download.url.starts_with("https://github.com/"));
            assert!(!download.url.contains("latest") && !download.url.contains("continuous"));
            assert!(download.sha256.parse::<Digest>().is_ok());
        }
    }

    /// The crate and the packages have to mean the same WebRTC.
    #[test]
    fn webrtc_is_the_one_that_the_crate_for_it_expects() {
        let lock = include_str!("../../../Cargo.lock").replace('\r', "");
        let entry = format!("name = \"webrtc-sys-build\"\nversion = \"{WEBRTC_SYS_BUILD}\"\n");
        assert!(
            lock.contains(&entry),
            "is WEBRTC_TAG of the new one the same?"
        );

        for arch in [Arch::X64, Arch::Arm64] {
            let all = SYSTEMS.map(|system| webrtc(system, arch));
            for (download, folder) in all.into_iter().chain([webrtc_for_android(arch)]) {
                let ending = format!("/webrtc-a6e4448/webrtc-{folder}.zip");
                assert!(download.url.ends_with(&ending));
            }
        }
    }

    /// The crate, the packs and the app have to mean the same Chromium.
    #[test]
    fn cef_is_the_one_that_the_crate_for_it_expects() {
        let lock = include_str!("../../../Cargo.lock").replace('\r', "");
        let (_, after) = lock.split_once("name = \"cef\"\nversion = \"").unwrap();
        let (version, _) = after.split_once('"').unwrap();
        assert_eq!(version.split_once('+').unwrap().1, ENGINE);

        for system in SYSTEMS {
            for arch in [Arch::X64, Arch::Arm64] {
                let (download, folder) = cef(system, arch);
                assert_eq!(
                    download.url.replace("%2B", "+"),
                    format!("https://cef-builds.spotifycdn.com/{folder}.tar.bz2")
                );
                assert!(folder.starts_with(&format!("cef_binary_{ENGINE}+")));
                assert!(download.sha256.parse::<Digest>().is_ok());
            }
        }
    }

    #[rstest]
    #[case::same(
        "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824",
        true
    )]
    #[case::other(
        "56997fdefe25e7928a1a68b4583d08b240b66cf660234053b20131a74cc082f4",
        false
    )]
    fn a_file_that_changed_is_not_used(#[case] sha256: &'static str, #[case] is_good: bool) {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("tool"), "hello").unwrap();
        let download = Download {
            url: "https://example.com/tool",
            sha256,
        };

        assert_eq!(download.get(folder.path()).is_ok(), is_good);
    }
}
