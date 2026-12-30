//! The installer for Windows, which NSIS makes from `windows/installer.nsi`.

#[cfg(test)]
#[cfg(windows)]
mod sandbox;

use std::{
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context as _, Result, bail};
use veyvox_update::{Arch, Kind, System};

use crate::{
    downloads::{MAKENSIS, NSIS},
    release::{HOMEPAGE, Named, VERSION, file_name, numbers},
    run::run,
    staging::{self, Access, Order},
};

/// The runtime of Visual C++ that the app needs: Skia comes compiled for the one in these
/// files. Beside the program they need no installation and no administrator.
const RUNTIME: [&str; 3] = ["msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"];
/// Who publishes it.
const PUBLISHER: &str = "Veyvox";

/// Makes the installer. `runtime` is the folder of Visual Studio with [`RUNTIME`] for this
/// architecture. With `sandbox` it changes nothing but that folder, for tests.
///
/// # Errors
///
/// If something is missing or NSIS refuses it.
pub(crate) fn setup(order: &Order, runtime: &Path, sandbox: Option<&Path>) -> Result<PathBuf> {
    let work = tempfile::tempdir()?;
    let stage = work.path().join("stage");
    let programs = ["Veyvox.exe", "veyvox-call.exe", "veyvox-embed.dll"];
    staging::put_programs(order, &stage, programs)?;
    staging::put_licences(&order.webrtc_licence(), &stage)?;
    for name in RUNTIME {
        staging::put(&runtime.join(name), &stage.join(name), Access::Read)?;
    }

    let mut names = fs::read_dir(&stage)?
        .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
        .collect::<Result<Vec<_>>>()?;
    names.sort();
    let files = work.path().join("files.nsh");
    fs::write(&files, macros(&stage, &names))?;

    fs::create_dir_all(&order.out)?;
    let out = file_name(VERSION, System::Windows, Kind::Setup, order.arch);
    let out = std::path::absolute(order.out.join(out))?;
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("windows");
    let makensis = NSIS.unpack(&order.cache)?.join(MAKENSIS);
    let mut nsis = Command::new(makensis);
    nsis.args(["-V2", "-WX", "-INPUTCHARSET", "UTF8"])
        .args(defines(order.arch, staging::kilobytes(&stage)?)?)
        .arg(define("OUT", &out.display().to_string()))
        .arg(define("FILES", &files.display().to_string()))
        .arg(define(
            "ICON",
            &staging::icons().join("icon.ico").display().to_string(),
        ));
    if let Some(sandbox) = sandbox {
        let sandbox = std::path::absolute(sandbox)?;
        nsis.arg(define("SANDBOX", &sandbox.display().to_string()));
    }
    run(nsis.arg("installer.nsi").current_dir(source))?;
    if !out.exists() {
        bail!("NSIS made no installer");
    }
    Ok(out)
}

fn define(name: &str, value: &str) -> String {
    format!("-D{name}={value}")
}

/// What the script has to know about this release.
fn defines(arch: Arch, kilobytes: u64) -> Result<Vec<String>> {
    let [major, minor, patch, build] = numbers(VERSION)?;
    Ok(vec![
        define("VERSION", VERSION),
        define(
            "VERSION_NUMBERS",
            &format!("{major}.{minor}.{patch}.{build}"),
        ),
        define("ARCH", &Named(arch).to_string()),
        define("KILOBYTES", &kilobytes.to_string()),
        define("PUBLISHER", PUBLISHER),
        define("HOMEPAGE", HOMEPAGE),
    ])
}

/// The three things that the script does with every file. Written from what is in the
/// package, so the uninstaller knows all of it and nothing else.
fn macros(stage: &Path, names: &[String]) -> String {
    let mut text = String::new();
    let mut add = |head: &str, line: &dyn Fn(&str) -> String| {
        _ = writeln!(text, "!macro {head}");
        for name in names {
            _ = writeln!(text, "  {}", line(name));
        }
        _ = writeln!(text, "!macroend");
    };
    add("extractFiles", &|name| {
        format!("File \"{}\"", stage.join(name).display())
    });
    add("placeFiles", &|name| {
        format!("StrCpy $R8 \"{name}\"\n  Call placeFile")
    });
    add("removeFiles FOLDER", &|name| {
        format!("!insertmacro remove \"${{FOLDER}}\\{name}\"")
    });
    text
}

/// The folder with [`RUNTIME`] of the newest Visual Studio on this computer.
///
/// # Errors
///
/// If there is none with it.
pub(crate) fn find_runtime(arch: Arch) -> Result<PathBuf> {
    let programs = std::env::var_os("ProgramFiles(x86)").context("this is not Windows")?;
    let vswhere = Path::new(&programs).join("Microsoft Visual Studio/Installer/vswhere.exe");
    let found = Command::new(vswhere)
        .args(["-latest", "-products", "*", "-utf8", "-find"])
        .arg(format!(
            r"VC\Redist\MSVC\*\{}\Microsoft.VC*.CRT\{}",
            Named(arch),
            RUNTIME[0]
        ))
        .output()
        .context("cannot look for Visual Studio")?;
    let found = String::from_utf8(found.stdout)?;
    // The versions are folders whose names have the same length.
    let newest = found.lines().max().map(Path::new).and_then(Path::parent);
    newest
        .map(Path::to_owned)
        .context("Visual Studio has no runtime for this architecture")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCRIPT: &str = include_str!("../../windows/installer.nsi");
    const TEXTS: &str = include_str!("../../windows/languages.nsh");

    /// The part of the script after the names of everything that it touches.
    fn body() -> &'static str {
        let (names, body) = SCRIPT.split_once("; New files wait here").unwrap();
        assert!(names.contains("!ifdef SANDBOX"));
        body
    }

    #[test]
    fn the_uninstaller_knows_every_file_and_no_other() {
        let names = ["Veyvox.exe".to_owned(), "msvcp140.dll".to_owned()];

        let macros = macros(Path::new("stage"), &names);

        assert_eq!(
            macros
                .lines()
                .filter(|line| line.contains("!insertmacro remove"))
                .collect::<Vec<_>>(),
            [
                "  !insertmacro remove \"${FOLDER}\\Veyvox.exe\"",
                "  !insertmacro remove \"${FOLDER}\\msvcp140.dll\"",
            ]
        );
        assert_eq!(macros.matches("Call placeFile").count(), names.len());
        assert_eq!(macros.matches("  File \"").count(), names.len());
    }

    /// Whoever has the app of Electron gets this one in its place.
    #[test]
    fn it_has_the_identity_of_the_installers_before_it() {
        for text in [
            r#"!define GUID "c4818aeb-6375-597e-82db-de155b352418""#,
            r#"!define INSTALL_KEY "Software\${GUID}""#,
            r#"!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${GUID}""#,
            r#"!define APP_ID "io.github.bernardokcosta.veyvox""#,
            r#"!define PROGRAM "Veyvox.exe""#,
            r#"!define UNINSTALLER "Uninstall Veyvox.exe""#,
            r#"!define PROGRAMS_OF_PERSON "$LOCALAPPDATA\Programs""#,
            r#"!define PROGRAMS_OF_ALL "$PROGRAMFILES64""#,
        ] {
            assert!(SCRIPT.contains(text), "{text}");
        }
        for argument in ["--updated", "--force-run", "/allusers", "/currentuser"] {
            assert!(SCRIPT.contains(&format!("!insertmacro readArgument \"{argument}\"")));
        }
    }

    /// A test build must be able to run on the computer of somebody who uses the app.
    #[test]
    fn an_installer_for_tests_touches_only_its_folder() {
        for folder in [
            "$DESKTOP",
            "$SMPROGRAMS",
            "$QUICKLAUNCH",
            "$LOCALAPPDATA",
            "$APPDATA",
            "$PROGRAMFILES",
            "$PROFILE",
        ] {
            assert!(!body().contains(folder), "{folder} is not in a name");
        }
        let starts = body().match_indices("!insertmacro useSandbox");
        assert_eq!(starts.count(), 2, "both programs start with it");
        for start in ["Function .onInit", "Function un.onInit"] {
            let (_, after) = body().split_once(start).unwrap();
            let mut lines = after.lines().map(str::trim).filter(|line| !line.is_empty());
            assert_eq!(lines.next(), Some("SetRegView 64"));
            assert_eq!(lines.next(), Some("!insertmacro useSandbox"));
        }
    }

    /// What somebody has in the folder, or in the app, is not ours to remove.
    #[test]
    fn whole_folders_are_only_removed_if_the_app_made_them() {
        let removed: Vec<_> = SCRIPT
            .lines()
            .filter_map(|line| line.trim().strip_prefix("RMDir /r "))
            .collect();

        assert_eq!(
            removed,
            [
                r#""$R7\resources""#,
                r#""$R7\locales""#,
                r#""${INCOMING}""#,
                r#""${INCOMING}""#,
                r#""${INCOMING}""#,
                r#""${CHROMIUM}""#,
            ]
        );
    }

    #[test]
    fn every_text_is_there_in_every_language() {
        let languages: Vec<_> = TEXTS
            .lines()
            .filter_map(|line| line.strip_prefix("!insertmacro MUI_LANGUAGE \""))
            .map(|rest| rest.trim_end_matches('"').to_uppercase())
            .collect();
        assert_eq!(languages[0], "ENGLISH");
        assert!(languages.len() >= 28);

        for text in [
            "chooseOptions",
            "whoIsItFor",
            "forEverybody",
            "onlyForMe",
            "isRunning",
            "cannotBeClosed",
            "otherProcessor",
        ] {
            assert!(SCRIPT.contains(&format!("$({text})")), "{text} is not used");
            for language in &languages {
                let start = format!("LangString {text} ${{LANG_{language}}} \"");
                assert_eq!(TEXTS.matches(&start).count(), 1, "{start}");
            }
        }
    }

    #[test]
    fn the_script_learns_the_version_and_the_architecture() {
        let defines = defines(Arch::Arm64, 7).unwrap();

        assert!(defines.contains(&format!("-DVERSION={VERSION}")));
        assert!(defines.contains(&"-DARCH=arm64".to_owned()));
        assert!(defines.contains(&"-DKILOBYTES=7".to_owned()));
    }
}
