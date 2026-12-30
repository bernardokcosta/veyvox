//! The package for Android. It is made with the tools of the Android SDK and those of Java, and
//! needs nothing else.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context as _, Result, bail, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use sha2::{Digest as _, Sha256};

use crate::{
    run::{output, run},
    staging::{self, Access},
};

/// What Android knows the app by. Another one would be another app.
const ID: &str = "io.github.bernardokcosta.veyvox";
/// Android 9: before it there is no way to keep the sound of a call while nobody sees it.
const OLDEST: &str = "28";
/// Which rules of Android the app keeps.
const TARGET: &str = "34";
/// What it is compiled with: names of what newer versions have, and nothing more.
const PLATFORM: &str = "android-36";
const TOOLS: &str = "36.0.0";
/// The library, as `System.loadLibrary` wants it.
const LIBRARY: &str = "libveyvox_android.so";

/// Where the licences are in the package.
const LICENCES: &str = "assets/licences";
/// What [`crate::library`] puts beside a library.
pub(crate) const WEBRTC_LICENCE: &str = "LICENSE.webrtc.md";

/// The key of a release and its password.
const KEYSTORE: &str = "ANDROID_RELEASE_KEYSTORE_BASE64";
const PASSWORD: &str = "ANDROID_RELEASE_KEYSTORE_PASSWORD";
/// What the tool that signs reads the password from.
const PASSWORD_FOR_TOOL: &str = "VEYVOX_APK_KEY_PASSWORD";
/// Everybody may know that of a key that signs nothing but tries.
const PREVIEW_PASSWORD: &str = "veyvox-dev";

/// The highest number that a beta can have.
const HIGHEST_BETA: u32 = 55;

/// What Android plays while the app is closed. Otherwise the app plays them.
const SOUNDS: [&str; 2] = ["call_ringing", "message"];

/// What a package is made of, and where it goes.
#[derive(Debug, Clone)]
pub(crate) struct Order {
    /// What cargo made for each kind of processor, as Android calls that.
    pub(crate) libraries: Vec<(&'static str, PathBuf)>,
    pub(crate) sdk: PathBuf,
    /// Where the key for tries stays, so that one can replace another on a phone.
    pub(crate) cache: PathBuf,
    pub(crate) out: PathBuf,
}

/// Makes `Veyvox-VERSION-android.apk`, and a file with its checksum.
///
/// # Errors
///
/// If a part or a tool is missing or a tool fails.
pub(crate) fn package(order: &Order, version: &str) -> Result<PathBuf> {
    ensure!(!order.libraries.is_empty(), "there is no library in it");
    let tools = Tools::new(&order.sdk)?;
    // Some of the tools find nothing below a folder with letters like é in its name, so they
    // work on a copy and hear only of what is below that.
    let work = tempfile::tempdir()?;
    let work = work.path();
    copy(&staging::repository().join("crates/android"), work)?;

    for sound in SOUNDS {
        let from = staging::repository().join("packages/web/public/sounds");
        let name = format!("{sound}.ogg");
        staging::put(
            &from.join(&name),
            &work.join("res/raw").join(&name),
            Access::Read,
        )?;
    }

    let mut compile_resources = tools.native("aapt2", work);
    compile_resources.args(["compile", "--dir", "res", "-o", "resources.zip"]);
    run(&mut compile_resources)?;
    let code = version_code(version)?.to_string();
    let mut link = tools.native("aapt2", work);
    link.args(["link", "-I"]).arg(&tools.platform);
    link.args(["--manifest", "AndroidManifest.xml", "--java", "java"]);
    link.args(["--min-sdk-version", OLDEST, "--target-sdk-version", TARGET]);
    link.args(["--version-code", &code, "--version-name", version]);
    link.args(["-o", "parts.apk", "resources.zip"]);
    run(&mut link)?;

    compile(&tools, work)?;
    for (kind, library) in &order.libraries {
        let place = work.join("lib").join(kind).join(LIBRARY);
        staging::put(library, &place, Access::Read)?;
    }
    let (_, library) = &order.libraries[0];
    let webrtc = library.with_file_name(WEBRTC_LICENCE);
    staging::put_licences(&webrtc, &work.join(LICENCES))?;
    let mut add = jdk("jar");
    // Libraries are packed too, and Android unpacks the one it needs when it installs: for a
    // package with two of them that takes less room on the phone than leaving them as they are.
    add.args(["--update", "--no-manifest", "--file", "parts.apk"]);
    add.args(["classes.dex", "lib", LICENCES]);
    run(add.current_dir(work))?;
    let mut align = tools.native("zipalign", work);
    align.args(["-P", "16", "-f", "4", "parts.apk", "aligned.apk"]);
    run(&mut align)?;

    let name = format!("Veyvox-{version}-android.apk");
    let signed = work.join(&name);
    sign(order, &tools, &work.join("aligned.apk"), &signed)?;
    check(&tools, work, &name, version, &code)?;
    let package = order.out.join(&name);
    let bytes = fs::read(&signed)?;
    let sum = Sha256::digest(&bytes);
    let sum: Vec<_> = sum.iter().map(|byte| format!("{byte:02x}")).collect();
    let sum = format!("{}  {name}\n", sum.concat());
    staging::write(&package, bytes, Access::Read)?;
    staging::write(&order.out.join(format!("{name}.sha256")), sum, Access::Read)?;
    Ok(package)
}

/// A program of the JDK. Not all of them are where every program is found.
fn jdk(name: &str) -> Command {
    match env::var_os("JAVA_HOME") {
        Some(home) => {
            let folder = Path::new(&home).join("bin");
            Command::new(folder.join(format!("{name}{}", env::consts::EXE_SUFFIX)))
        }
        None => Command::new(name),
    }
}

/// The programs of the SDK.
struct Tools {
    folder: PathBuf,
    platform: PathBuf,
}

impl Tools {
    fn new(sdk: &Path) -> Result<Self> {
        let tools = Self {
            folder: sdk.join("build-tools").join(TOOLS),
            platform: sdk.join("platforms").join(PLATFORM).join("android.jar"),
        };
        ensure!(tools.folder.is_dir(), "the SDK has no build-tools;{TOOLS}");
        ensure!(
            tools.platform.is_file(),
            "the SDK has no platforms;{PLATFORM}"
        );
        Ok(tools)
    }

    /// One that works in this folder.
    fn native(&self, name: &str, folder: &Path) -> Command {
        let program = format!("{name}{}", env::consts::EXE_SUFFIX);
        let mut command = Command::new(self.folder.join(program));
        command.current_dir(folder);
        command
    }

    /// One that is written in Java.
    fn java(&self, jar: &str) -> Command {
        let mut command = jdk("java");
        command.arg("-cp").arg(self.folder.join("lib").join(jar));
        command
    }
}

/// Copies the sources that the tools read.
fn copy(from: &Path, to: &Path) -> Result<()> {
    let mut files = Vec::new();
    for ending in ["java", "png", "xml"] {
        find(from, ending, &mut files)?;
    }
    files.iter().try_for_each(|file| {
        let place = to.join(file.strip_prefix(from)?);
        staging::put(file, &place, Access::Read)
    })
}

/// From Java to what phones run: `classes.dex` in `work`.
fn compile(tools: &Tools, work: &Path) -> Result<()> {
    let mut sources = Vec::new();
    find(&work.join("java"), "java", &mut sources)?;
    let classes = work.join("classes");
    let mut javac = jdk("javac");
    javac.args(["--release", "8", "-Xlint:deprecation", "-Xlint:-options"]);
    javac.args(["-Werror", "-encoding", "UTF-8", "-classpath"]);
    javac.arg(&tools.platform).arg("-d").arg(&classes);
    run(javac.args(&sources))?;

    let mut compiled = Vec::new();
    find(&classes, "class", &mut compiled)?;
    // There are more of them than a command may have words.
    let all: Vec<_> = compiled
        .iter()
        .map(|file| file.display().to_string())
        .collect();
    fs::write(work.join("classes.txt"), all.join("\n"))?;
    let mut d8 = tools.java("d8.jar");
    d8.current_dir(work).arg("com.android.tools.r8.D8");
    d8.args(["--release", "--min-api", OLDEST, "--lib"])
        .arg(&tools.platform);
    run(d8.args(["--output", ".", "@classes.txt"]))
}

/// All files with this ending below a folder.
fn find(folder: &Path, ending: &str, found: &mut Vec<PathBuf>) -> Result<()> {
    let files = fs::read_dir(folder).with_context(|| folder.display().to_string())?;
    for file in files {
        let file = file?.path();
        if file.is_dir() {
            find(&file, ending, found)?;
        } else if file.extension().is_some_and(|it| it == ending) {
            found.push(file);
        }
    }
    Ok(())
}

/// With the key of releases for a tag, and else with one that is made for tries. What is
/// signed with one cannot replace what is signed with the other.
fn sign(order: &Order, tools: &Tools, from: &Path, to: &Path) -> Result<()> {
    let folder = tempfile::tempdir()?;
    let (keystore, password) = if env::var("GITHUB_REF_TYPE").is_ok_and(|it| it == "tag") {
        // Neither of the errors says what is in them.
        let encoded = env::var(KEYSTORE).with_context(|| format!("{KEYSTORE} is not set"))?;
        let password = env::var(PASSWORD).with_context(|| format!("{PASSWORD} is not set"))?;
        let bytes = STANDARD.decode(encoded.split_whitespace().collect::<String>());
        let bytes = bytes
            .ok()
            .with_context(|| format!("{KEYSTORE} is no base64"))?;
        let file = folder.path().join("release.keystore");
        fs::write(&file, bytes)?;
        (file, password)
    } else {
        (preview_key(&order.cache)?, PREVIEW_PASSWORD.to_owned())
    };
    run(tools
        .java("apksigner.jar")
        .args(["com.android.apksigner.ApkSignerTool", "sign", "--ks"])
        .arg(keystore)
        .args(["--ks-pass", &format!("env:{PASSWORD_FOR_TOOL}"), "--out"])
        .args([to, from])
        .env(PASSWORD_FOR_TOOL, password))
}

fn preview_key(cache: &Path) -> Result<PathBuf> {
    let file = cache.join("preview.keystore");
    if !file.is_file() {
        fs::create_dir_all(cache)?;
        run(jdk("keytool")
            .args(["-genkeypair", "-alias", "veyvox-dev", "-keyalg", "RSA"])
            .args([
                "-keysize",
                "2048",
                "-validity",
                "3650",
                "-dname",
                "CN=Veyvox CI",
            ])
            .args(["-storepass", PREVIEW_PASSWORD, "-keypass", PREVIEW_PASSWORD])
            .arg("-keystore")
            .arg(&file))?;
    }
    Ok(file)
}

/// Looks at the package as Android will.
fn check(tools: &Tools, work: &Path, name: &str, version: &str, code: &str) -> Result<()> {
    let about = output(tools.native("aapt2", work).args(["dump", "badging", name]))?;
    let has = |line: &str| about.lines().any(|it| it.trim_end().starts_with(line));
    for line in [
        format!("package: name='{ID}' versionCode='{code}' versionName='{version}'"),
        format!("minSdkVersion:'{OLDEST}'"),
        format!("targetSdkVersion:'{TARGET}'"),
        format!("launchable-activity: name='{ID}.VeyvoxActivity'"),
    ] {
        ensure!(has(&line), "the package lacks {line}\n{about}");
    }
    run(tools
        .java("apksigner.jar")
        .args(["com.android.apksigner.ApkSignerTool", "verify"])
        .arg(work.join(name)))?;
    run(tools
        .native("zipalign", work)
        .args(["-c", "-P", "16", "4", name]))
}

/// The number that Android compares versions by: one byte for each part. A beta has no room of
/// its own there, so it takes a number between the versions before and the one it leads to,
/// which only works for `x.y.0`: 1.19.0-beta-1 is what 1.18.201 would be.
fn version_code(version: &str) -> Result<u32> {
    let (release, beta) = match version.split_once("-beta-") {
        Some((release, beta)) => (release, Some(beta)),
        None => (version, None),
    };
    let parts = release.split('.').map(str::parse::<u8>);
    let parts: Vec<_> = parts
        .collect::<std::result::Result<_, _>>()
        .unwrap_or_default();
    let [major, minor, patch] = parts[..] else {
        bail!("not a version for Android: {version}. Its three numbers go up to 255.");
    };
    let code = u32::from_be_bytes([1, major, minor, patch]);
    let Some(beta) = beta else {
        return Ok(code);
    };
    match beta.parse() {
        Ok(beta @ 1..=HIGHEST_BETA) if patch == 0 => Ok(code - HIGHEST_BETA - 1 + beta),
        _ => bail!("no room for {version}: betas are for x.y.0, up to beta-{HIGHEST_BETA}."),
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[test]
    fn a_beta_is_newer_than_what_was_before_and_older_than_what_it_leads_to() {
        let codes = [
            "1.18.4",
            "1.19.0-beta-1",
            "1.19.0-beta-2",
            "1.19.0",
            "1.19.1",
        ];
        let codes = codes.map(|version| version_code(version).unwrap());

        assert!(codes.is_sorted());
        assert_eq!(codes[3], 0x0101_1300);
        assert_eq!(codes[1], version_code("1.18.201").unwrap());
    }

    #[rstest]
    #[case("1.19")]
    #[case("1.256.0")]
    #[case("1.19.0-rc-1")]
    #[case("1.19.1-beta-1")]
    #[case("1.19.0-beta-0")]
    #[case("1.19.0-beta-56")]
    fn what_android_has_no_number_for_is_refused(#[case] version: &str) {
        assert!(version_code(version).is_err());
    }
}
