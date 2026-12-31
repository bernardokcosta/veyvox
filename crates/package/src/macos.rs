//! The app for macOS and the image that people drag it out of.
//!
//! There is no certificate of Apple for this app. So it is signed without a name, which is
//! enough for macOS to start it after the person allowed it once.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use anyhow::Result;
use veyvox_update::{Kind, System};

use crate::{
    release::{VERSION, file_name, numbers},
    run::{run, run_again},
    staging::{self, Access, Order},
};

const BUNDLE: &str = "Veyvox.app";
const PROGRAM: &str = "Veyvox";
const ENGINE: &str = "veyvox-call";
const EMBED: &str = "veyvox-embed";
const ID: &str = "io.github.bernardokcosta.veyvox";

/// Makes the image. Needs `codesign` and `hdiutil`, so it only works on macOS.
///
/// # Errors
///
/// If something is missing or one of them refuses it.
pub(crate) fn package(order: &Order) -> Result<PathBuf> {
    let work = tempfile::tempdir()?;
    let image = work.path().join("image");
    let bundle = image.join(BUNDLE);
    put_bundle(order, &bundle)?;

    let entitlements = Path::new(env!("CARGO_MANIFEST_DIR")).join("macos/entitlements.plist");
    // What is inside first: the signature of the app covers it.
    for (program, id) in [(ENGINE, "call"), (EMBED, "embed")] {
        let program = bundle.join("Contents/MacOS").join(program);
        run(&mut signing(&program, &format!("{ID}.{id}"), &entitlements))?;
    }
    run(&mut signing(&bundle, ID, &entitlements))?;
    let mut check = Command::new("codesign");
    run(check.args(["--verify", "--deep", "--strict"]).arg(&bundle))?;

    let mut link = Command::new("ln");
    run(link
        .args(["-s", "/Applications"])
        .arg(image.join("Applications")))?;
    fs::create_dir_all(&order.out)?;
    let file = order
        .out
        .join(file_name(VERSION, System::Macos, Kind::Dmg, order.arch));
    let mut hdiutil = Command::new("hdiutil");
    hdiutil
        .args(["create", "-ov", "-fs", "HFS+", "-format", "UDZO"])
        .args(["-volname", &format!("Veyvox {VERSION}"), "-srcfolder"])
        .args([&image, &file]);
    // While macOS looks through the new files, the image of them is said to be busy.
    run_again(&mut hdiutil, 5, Duration::from_secs(10))?;
    Ok(file)
}

fn put_bundle(order: &Order, bundle: &Path) -> Result<()> {
    let contents = bundle.join("Contents");
    let programs = contents.join("MacOS");
    staging::put_programs(order, &programs, [PROGRAM, ENGINE, EMBED])?;
    let resources = contents.join("Resources");
    staging::put_licences(&order.webrtc_licence(), &resources)?;
    let icon = staging::icons().join("icon.icns");
    staging::put(&icon, &resources.join("icon.icns"), Access::Read)?;
    staging::write(&contents.join("Info.plist"), about()?, Access::Read)
}

/// What macOS knows about the app before it starts.
fn about() -> Result<String> {
    let [major, minor, patch, build] = numbers(VERSION)?;
    Ok(include_str!("../macos/Info.plist")
        .replace('\r', "")
        .replace("@VERSION@", VERSION)
        // Three numbers at most, and larger with every release.
        .replace(
            "@BUILD@",
            &format!("{major}.{minor}.{}", patch * 100_000 + build),
        ))
}

fn signing(what: &Path, id: &str, entitlements: &Path) -> Command {
    let mut codesign = Command::new("codesign");
    codesign
        // `-` is nobody. Such a signature needs no server for its time.
        .args(["--force", "--sign", "-", "--timestamp=none"])
        .args(["--identifier", id, "--entitlements"])
        .args([entitlements, what]);
    codesign
}

#[cfg(test)]
mod tests {
    use veyvox_update::Arch;

    use super::*;

    /// The text of a key in a list of properties.
    fn text<'a>(plist: &'a str, key: &str) -> Option<&'a str> {
        let (_, after) = plist.split_once(&format!("<key>{key}</key>"))?;
        let (_, after) = after.split_once("<string>")?;
        after.split_once("</string>").map(|(text, _)| text)
    }

    #[test]
    fn macos_knows_the_app_and_why_it_asks() {
        let about = about().unwrap();

        assert_eq!(text(&about, "CFBundleIdentifier"), Some(ID));
        assert_eq!(text(&about, "CFBundleExecutable"), Some(PROGRAM));
        assert_eq!(text(&about, "CFBundleShortVersionString"), Some(VERSION));
        assert_eq!(text(&about, "LSMinimumSystemVersion"), Some("12.3"));
        for reason in ["AudioCapture", "Camera", "Microphone"] {
            let key = format!("NS{reason}UsageDescription");
            assert!(text(&about, &key).is_some_and(|it| it.starts_with("Veyvox needs")));
        }
        for scheme in ["veyvox", "backspace"] {
            assert!(about.contains(&format!("<string>{scheme}</string>")));
        }
        assert!(!about.contains('@'));
    }

    #[test]
    fn the_app_has_its_programs_beside_each_other() {
        let folder = tempfile::tempdir().unwrap();
        let order = staging::testing::order(folder.path(), Arch::Arm64);
        let bundle = folder.path().join(BUNDLE);

        put_bundle(&order, &bundle).unwrap();

        for file in [
            "MacOS/Veyvox",
            "MacOS/veyvox-call",
            "Resources/icon.icns",
            "Resources/LICENSE.txt",
            "Info.plist",
        ] {
            assert!(bundle.join("Contents").join(file).exists(), "{file}");
        }
    }

    #[test]
    fn a_signature_names_nobody_and_allows_what_calls_need() {
        let command = signing(Path::new("a.app"), ID, Path::new("e.plist"));
        let arguments: Vec<_> = command.get_args().map(|it| it.to_string_lossy()).collect();
        let entitlements = include_str!("../macos/entitlements.plist");

        assert_eq!(
            arguments[..4],
            ["--force", "--sign", "-", "--timestamp=none"]
        );
        assert_eq!(arguments.last().unwrap(), "a.app");
        for device in ["camera", "audio-input"] {
            let key = format!("<key>com.apple.security.device.{device}</key>");
            assert!(entitlements.contains(&key));
        }
    }
}
