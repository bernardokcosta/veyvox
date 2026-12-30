//! What cargo makes for Android: the library that is in the package.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Result, bail, ensure};
use veyvox_update::Arch;

use crate::{
    android, downloads,
    run::run,
    staging::{self, Access},
};

/// NDK r30. WebRTC is made with a C++ library that older ones do not have yet.
const NDK: &str = "30.";
/// As in `android.rs`.
const OLDEST: &str = "28";
/// Phones with larger pages of memory load nothing that is cut finer.
const PAGES: &str = "-Clink-arg=-Wl,-z,max-page-size=16384";
/// The one name that libjpeg has in WebRTC and in Skia: the others begin with `chromium_` in
/// WebRTC. Both are in this library, so whether it can be linked would be a matter of luck.
const OWN_NAME: &str = "jpeg_natural_order=chromium_jpeg_natural_order";

/// What to make, and what with.
#[derive(Debug, Clone)]
pub(crate) struct Order {
    pub(crate) arch: Arch,
    pub(crate) ndk: PathBuf,
    /// One of cargo.
    pub(crate) profile: String,
    pub(crate) cache: PathBuf,
}

/// Makes it, and says where it is. The licence of WebRTC is beside it.
///
/// # Errors
///
/// If the NDK is another one, or cargo fails.
pub(crate) fn build(order: &Order) -> Result<PathBuf> {
    let about = fs::read_to_string(order.ndk.join("source.properties")).unwrap_or_default();
    ensure!(
        is_right_ndk(&about),
        "{} is not the NDK r30",
        order.ndk.display()
    );
    let target = target(order.arch);
    let (webrtc, folder) = downloads::webrtc_for_android(order.arch);
    let webrtc = webrtc.unpack(&order.cache)?.join(folder);
    let programs = programs(&order.ndk)?;
    tell_apart(&programs, &webrtc.join("lib"))?;

    let repository = staging::repository();
    let output = env::var_os("CARGO_TARGET_DIR").map_or_else(
        || repository.join("target/android"),
        |folder| repository.join(folder),
    );
    let mut cargo = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    cargo
        .args(["build", "--locked", "-p", "veyvox-android"])
        .args(["--target", target, "--profile", &order.profile])
        .current_dir(&repository)
        .env("CARGO_TARGET_DIR", &output)
        .env("ANDROID_NDK_HOME", &order.ndk)
        .env("ANDROID_NDK_ROOT", &order.ndk)
        .env("ANDROID_NDK", &order.ndk)
        .env("LK_CUSTOM_WEBRTC", &webrtc)
        .envs(compiler(&programs, target));
    run(&mut cargo)?;

    // The folder of the profile `dev` has another name.
    let profile = match order.profile.as_str() {
        "dev" => "debug",
        other => other,
    };
    let folder = output.join(target).join(profile);
    let licence = folder.join(android::WEBRTC_LICENCE);
    staging::put(&webrtc.join("LICENSE.md"), &licence, Access::Read)?;
    Ok(folder.join("libveyvox_android.so"))
}

/// Gives WebRTC its own name for what Skia has too, once.
fn tell_apart(programs: &Path, folder: &Path) -> Result<()> {
    let done = folder.join("libwebrtc.renamed");
    if done.exists() {
        return Ok(());
    }
    let library = folder.join("libwebrtc.a");
    let renamed = folder.join("libwebrtc.new");
    let program = format!("llvm-objcopy{}", env::consts::EXE_SUFFIX);
    run(Command::new(programs.join(program))
        .args(["--redefine-sym", OWN_NAME])
        .args([&library, &renamed]))?;
    fs::rename(renamed, library)?;
    fs::write(done, OWN_NAME)?;
    Ok(())
}

fn is_right_ndk(about: &str) -> bool {
    let lines = about.lines().filter_map(|line| line.split_once('='));
    let mut revisions = lines.filter(|(name, _)| name.trim() == "Pkg.Revision");
    revisions.any(|(_, revision)| revision.trim().starts_with(NDK))
}

const fn target(arch: Arch) -> &'static str {
    match arch {
        Arch::X64 => "x86_64-linux-android",
        Arch::Arm64 => "aarch64-linux-android",
    }
}

/// Where the NDK has its compiler for this computer. It runs on a Mac with an ARM processor
/// as well.
fn programs(ndk: &Path) -> Result<PathBuf> {
    let host = match env::consts::OS {
        "windows" => "windows-x86_64",
        "linux" => "linux-x86_64",
        "macos" => "darwin-x86_64",
        other => bail!("there is no NDK for {other}"),
    };
    Ok(ndk.join("toolchains/llvm/prebuilt").join(host).join("bin"))
}

/// What cargo and the crate `cc` read to compile for this target.
fn compiler(programs: &Path, target: &str) -> [(String, PathBuf); 5] {
    let script = if cfg!(windows) { ".cmd" } else { "" };
    let clang = programs.join(format!("{target}{OLDEST}-clang{script}"));
    let clang_cpp = programs.join(format!("{target}{OLDEST}-clang++{script}"));
    let archiver = programs.join(format!("llvm-ar{}", env::consts::EXE_SUFFIX));
    let name = target.replace('-', "_");
    let cargo = format!("CARGO_TARGET_{}", name.to_uppercase());
    [
        (format!("CC_{name}"), clang.clone()),
        (format!("CXX_{name}"), clang_cpp),
        (format!("AR_{name}"), archiver),
        (format!("{cargo}_LINKER"), clang),
        (format!("{cargo}_RUSTFLAGS"), PAGES.into()),
    ]
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::right("Pkg.Desc = Android NDK\nPkg.Revision = 30.0.16248370\n", true)]
    #[case::older("Pkg.Desc = Android NDK\nPkg.Revision = 27.3.13750724\n", false)]
    #[case::none("", false)]
    fn only_the_ndk_that_fits_webrtc_is_used(#[case] about: &str, #[case] is_right: bool) {
        assert_eq!(is_right_ndk(about), is_right);
    }

    #[test]
    fn cargo_is_told_of_the_compiler_for_the_oldest_android() {
        let told = compiler(Path::new("bin"), target(Arch::Arm64));

        let linker = told
            .iter()
            .find(|(name, _)| name == "CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER");
        let linker = linker.unwrap().1.file_stem().unwrap();
        assert_eq!(linker, "aarch64-linux-android28-clang");
    }
}
