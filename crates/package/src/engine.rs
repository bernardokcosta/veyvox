//! Chromium, which the app loads when somebody opens a game or a player for the first time.
//!
//! It is the one that the builds of CEF have, and no byte of it is ours: what is ours is in
//! the package of the app, as the small program `veyvox-embed`. The same version of CEF makes
//! the same pack, so installed apps can keep it.

use std::{
    fs::{self, File},
    io::{self, BufWriter, Write as _},
    num::NonZeroU64,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context as _, Result, ensure};
use lzma_rust2::{XzOptions, XzWriterMt};
use serde_json::json;
use veyvox_update::{Arch, Kind, System};

use crate::{
    downloads::cef,
    release::{VERSION, file_name},
    run::run,
};

/// How hard to press it. More takes much longer and saves next to nothing.
const PRESET: u32 = 6;
/// So much is pressed by one processor at a time. The pack does not depend on how many there
/// are.
const BLOCK: u64 = 32 * 1024 * 1024;
const PROCESSORS: u32 = 8;
/// What a Mac loads.
const FRAMEWORK: &str = "Chromium Embedded Framework.framework";
/// What only whoever compiles needs, and the program that a system administrator would have
/// to install: Linux has another sandbox since long ago.
const LEFT_OUT: [&str; 13] = [
    "BUILD.bazel",
    "CMakeLists.txt",
    "MODULE.bazel",
    "README.txt",
    "WORKSPACE",
    "archive.json",
    "bazel",
    "bootstrapc.exe",
    "chrome-sandbox",
    "cmake",
    "include",
    "libcef.lib",
    "libcef_dll",
];

/// Gets CEF and puts it into one folder, as the crate `cef-dll-sys` wants to find it.
///
/// # Errors
///
/// If it cannot be had, or is another one than it was.
pub(crate) fn arrange(system: System, arch: Arch, cache: &Path) -> Result<PathBuf> {
    let (download, name) = cef(system, arch);
    let target = cache.join(name);
    if target.exists() {
        return Ok(target);
    }
    let source = download.unpack(cache)?.join(name);
    let partial = cache.join(format!("{name}.partial"));
    if partial.exists() {
        fs::remove_dir_all(&partial)?;
    }
    fs::create_dir_all(&partial)?;
    for folder in ["Release", "Resources", "."] {
        let from = source.join(folder);
        // On a Mac the resources are in the framework.
        if from.exists() {
            move_all(&from, &partial)?;
        }
    }
    let about = json!({ "type": "minimal", "name": format!("{name}.tar.bz2"), "sha1": "" });
    fs::write(partial.join("archive.json"), about.to_string())?;
    fs::rename(&partial, &target)?;
    // Everything that is needed of it is in the other folder now.
    fs::remove_dir_all(source.parent().unwrap_or(&source))?;
    Ok(target)
}

fn move_all(from: &Path, to: &Path) -> io::Result<()> {
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let name = entry.file_name();
        if name != "Release" && name != "Resources" {
            fs::rename(entry.path(), to.join(name))?;
        }
    }
    Ok(())
}

/// Makes the pack of a system. On Linux it needs `strip`: what is in the library for whoever
/// looks for mistakes in Chromium is most of it.
///
/// # Errors
///
/// If something is missing or cannot be written.
pub(crate) fn pack(system: System, arch: Arch, cache: &Path, out: &Path) -> Result<PathBuf> {
    let chromium = arrange(system, arch, cache)?;
    let mut files = Vec::new();
    find(&chromium, Path::new(""), &mut files)?;
    files.sort();
    let library = match system {
        System::Windows => "libcef.dll",
        System::Linux => "libcef.so",
        System::Macos => FRAMEWORK,
    };
    ensure!(
        files.iter().any(|it| it.starts_with(library)),
        "{} is no Chromium",
        chromium.display()
    );

    let work = tempfile::tempdir()?;
    fs::create_dir_all(out)?;
    let file = out.join(file_name(VERSION, system, Kind::Engine, arch));
    let mut options = XzOptions::with_preset(PRESET);
    options.set_block_size(NonZeroU64::new(BLOCK));
    let writer = BufWriter::new(File::create(&file)?);
    let mut pack = tar::Builder::new(XzWriterMt::new(writer, options, PROCESSORS)?);
    for name in files {
        let mut source = chromium.join(&name);
        if system == System::Linux && is_library(&name) {
            let stripped = work.path().join("stripped");
            let mut strip = Command::new("strip");
            strip.args(["--strip-unneeded", "-o"]);
            run(strip.arg(&stripped).arg(&source))?;
            source = stripped;
        }
        add(&mut pack, &name, &source).with_context(|| name.display().to_string())?;
    }
    pack.into_inner()?.finish()?.flush()?;
    eprintln!(
        "{} has {} MB",
        file.display(),
        file.metadata()?.len() / 1_000_000
    );
    Ok(file)
}

fn is_library(name: &Path) -> bool {
    let name = name.file_name().unwrap_or_default().to_string_lossy();
    name.ends_with(".so") || name.contains(".so.")
}

/// Every file below a folder that belongs into the pack.
fn find(root: &Path, folder: &Path, found: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(root.join(folder))? {
        let entry = entry?;
        let name = folder.join(entry.file_name());
        if LEFT_OUT.iter().any(|it| name == Path::new(it)) {
            continue;
        }
        let kind = entry.file_type()?;
        // The app takes nothing else, and there is nothing else.
        ensure!(!kind.is_symlink(), "{} is a link", name.display());
        if kind.is_dir() {
            find(root, &name, found)?;
        } else {
            found.push(name);
        }
    }
    Ok(())
}

/// Nothing is said of a file but its name, its size and whether it runs: another day or
/// another computer makes the same pack.
fn add(pack: &mut tar::Builder<impl io::Write>, name: &Path, source: &Path) -> Result<()> {
    let file = File::open(source)?;
    let mut header = tar::Header::new_gnu();
    header.set_size(file.metadata()?.len());
    header.set_mode(0o755);
    header.set_mtime(0);
    pack.append_data(&mut header, name, file)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Read as _;

    use lzma_rust2::XzReader;

    use super::*;

    /// A folder that looks like [`arrange`] made it.
    fn arranged(cache: &Path) -> PathBuf {
        let folder = cache.join(cef(System::Windows, Arch::X64).1);
        for name in [
            "libcef.dll",
            "libcef.lib",
            "bootstrap.exe",
            "archive.json",
            "README.txt",
            "include/cef_app.h",
            "locales/en-US.pak",
            "LICENSE.txt",
            "CREDITS.html",
        ] {
            let file = folder.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, name).unwrap();
        }
        folder
    }

    #[test]
    fn a_pack_has_what_runs_and_its_licences_and_is_always_the_same() {
        let work = tempfile::tempdir().unwrap();
        arranged(work.path());
        let out = work.path().join("out");

        let file = pack(System::Windows, Arch::X64, work.path(), &out).unwrap();

        let first = fs::read(&file).unwrap();
        let mut archive = tar::Archive::new(XzReader::new(&first[..], false));
        let mut names = Vec::new();
        for entry in archive.entries().unwrap() {
            let mut entry = entry.unwrap();
            let mut text = String::new();
            entry.read_to_string(&mut text).unwrap();
            names.push(
                entry
                    .path()
                    .unwrap()
                    .display()
                    .to_string()
                    .replace('\\', "/"),
            );
            assert_eq!(names.last(), Some(&text));
        }
        assert_eq!(
            names,
            [
                "CREDITS.html",
                "LICENSE.txt",
                "bootstrap.exe",
                "libcef.dll",
                "locales/en-US.pak"
            ]
        );

        pack(System::Windows, Arch::X64, work.path(), &out).unwrap();
        assert!(fs::read(&file).unwrap() == first);
    }

    #[test]
    fn a_folder_without_chromium_is_no_engine() {
        let work = tempfile::tempdir().unwrap();
        fs::remove_file(arranged(work.path()).join("libcef.dll")).unwrap();

        assert!(pack(System::Windows, Arch::X64, work.path(), work.path()).is_err());
    }
}
