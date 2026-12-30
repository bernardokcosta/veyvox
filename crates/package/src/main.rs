//! Makes what people install from the three programs that cargo built, and the lists that tell
//! installed apps about it. See the section about packages in `docs/systems/clients.md`.

mod android;
mod crates;
mod downloads;
mod engine;
mod library;
mod linux;
mod lists;
mod macos;
mod release;
mod run;
mod staging;
mod windows;

use std::{
    collections::HashMap,
    env,
    fs::{self, OpenOptions},
    io::Write as _,
    path::{Path, PathBuf},
};

use anyhow::{Context as _, Result, bail};
use veyvox_update::{Arch, Signer, System};

use crate::{downloads::LLVM_PARTS, release::Named, staging::Order};

/// The environment variable with the private key for [`lists::sign`].
const SECRET: &str = "VEYVOX_UPDATE_SECRET";
/// The one with the public key that the app of this release was built with.
const KEY: &str = "VEYVOX_UPDATE_KEY";

const HELP: &str = "\
Usage: veyvox-package <command> [--option value]...

Packages. Each needs --app, --engine, --embed (the three programs), --webrtc (the folder of
the WebRTC in the engine) and --out (a folder), and takes --arch x64|arm64 and --cache (a folder):
  setup       the installer for Windows
              --runtime  the folder with the runtime of Visual C++, else that of Visual Studio
              --sandbox  an installer for tests, which changes nothing outside of this folder
  deb rpm appimage dmg

  library     what cargo makes for the next one. --arch, --ndk (else that in
              ANDROID_NDK_HOME), --profile (else phone), --cache
  apk         for Android. --arm64 and --x64 (the libraries, or only one of them), --sdk (else
              that in ANDROID_HOME), --out, --cache. A tag is signed with the key of releases,
              and everything else with one for tries that stays in the cache

What the app loads when somebody opens a game for the first time, into the folder --out:
  chromium    --system windows|linux|macos, --arch, --cache

Lists, for the folder --out with all packages of a release:
  feeds       latest*.yml, for the app of Electron
  sign        the signed list, with the private key in VEYVOX_UPDATE_SECRET. It must belong to
              the public one in VEYVOX_UPDATE_KEY, which the app was built with

Tools for the build. They print the folder:
  webrtc      --system windows|linux|macos, --arch, --cache
  cef         what veyvox-embed is compiled with, for CEF_PATH. --system, --arch, --cache
  llvm        a clang for the engine on Linux. --arch, --cache

  licences    the crates in --of page|server and their licences, into the file --out

  key         a new pair of keys. Writes the private one into the new file --out, and prints
              the public one";

fn main() -> Result<()> {
    let mut arguments = env::args().skip(1);
    let command = arguments.next().unwrap_or_default();
    if matches!(command.as_str(), "" | "help" | "--help") {
        println!("{HELP}");
        return Ok(());
    }
    let mut options = Options::read(arguments)?;
    let done = match command.as_str() {
        "setup" => {
            let order = options.order()?;
            let runtime = match options.take("runtime") {
                Some(folder) => folder.into(),
                None => windows::find_runtime(order.arch)?,
            };
            let sandbox = options.take("sandbox").map(PathBuf::from);
            options.end()?;
            windows::setup(&order, &runtime, sandbox.as_deref())?
        }
        "deb" => linux::deb::package(&options.only_order()?)?,
        "rpm" => linux::rpm::package(&options.only_order()?)?,
        "appimage" => linux::appimage::package(&options.only_order()?)?,
        "dmg" => macos::package(&options.only_order()?)?,
        "library" => {
            let order = options.library()?;
            options.end()?;
            library::build(&order)?
        }
        "apk" => {
            let order = options.phone()?;
            options.end()?;
            android::package(&order, env!("CARGO_PKG_VERSION"))?
        }
        "webrtc" => {
            let system = options.system()?;
            let (download, folder) = downloads::webrtc(system, options.arch()?);
            let cache = options.cache();
            options.end()?;
            download.unpack(&cache)?.join(folder)
        }
        "cef" => {
            let (system, arch, cache) = (options.system()?, options.arch()?, options.cache());
            options.end()?;
            engine::arrange(system, arch, &cache)?
        }
        "chromium" => {
            let (system, arch, cache) = (options.system()?, options.arch()?, options.cache());
            let out = options.folder("out")?;
            options.end()?;
            engine::pack(system, arch, &cache, &out)?
        }
        "llvm" => {
            let (download, folder) = downloads::llvm(options.arch()?);
            let cache = options.cache();
            options.end()?;
            let parts = LLVM_PARTS.map(|part| format!("{folder}/{part}"));
            download.unpack_only(&cache, &parts)?.join(folder)
        }
        "feeds" => {
            let folder = options.folder("out")?;
            options.end()?;
            lists::write_feeds(&folder)?;
            folder
        }
        "sign" => {
            let folder = options.folder("out")?;
            options.end()?;
            lists::sign(&folder, &signer()?)?;
            folder
        }
        "licences" => {
            let programs = options.programs()?;
            let file = options.folder("out")?;
            options.end()?;
            fs::write(&file, crates::licences(programs)?)?;
            file
        }
        "key" => {
            let file = options.folder("out")?;
            options.end()?;
            println!("{}", new_key(&file)?);
            return Ok(());
        }
        _ => bail!("there is no command {command}\n\n{HELP}"),
    };
    println!("{}", std::path::absolute(done)?.display());
    Ok(())
}

/// The private key that the workflow for releases has.
fn signer() -> Result<Signer> {
    let secret = env::var(SECRET).with_context(|| format!("{SECRET} is not set"))?;
    let public = env::var(KEY).with_context(|| format!("{KEY} is not set"))?;
    signer_for(&secret, &public)
}

/// With another key than that in the app, nobody would ever get an update again, and nobody
/// would see why.
fn signer_for(secret: &str, public: &str) -> Result<Signer> {
    // The errors say nothing about the text: this ends up in public logs.
    let signer = Signer::read(secret).with_context(|| format!("{SECRET} is no key"))?;
    if signer.key().to_string() != public.trim() {
        bail!("{SECRET} and {KEY} do not belong together");
    }
    Ok(signer)
}

/// Makes a pair of keys and gives back the public one. Never writes over a file: that could
/// be the only copy of the key that every installed app trusts.
fn new_key(file: &Path) -> Result<String> {
    let signer = Signer::generate()?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options
        .open(file)
        .with_context(|| format!("cannot make the new file {}", file.display()))?;
    writeln!(file, "{}", signer.secret())?;
    Ok(signer.key().to_string())
}

/// What follows a command.
#[derive(Debug, Default)]
struct Options(HashMap<String, String>);

impl Options {
    fn read(mut arguments: impl Iterator<Item = String>) -> Result<Self> {
        let mut options = HashMap::new();
        while let Some(argument) = arguments.next() {
            let name = argument
                .strip_prefix("--")
                .with_context(|| format!("{argument} is no option"))?;
            let value = arguments
                .next()
                .with_context(|| format!("--{name} needs a value"))?;
            if options.insert(name.to_owned(), value).is_some() {
                bail!("--{name} is there twice");
            }
        }
        Ok(Self(options))
    }

    fn take(&mut self, name: &str) -> Option<String> {
        self.0.remove(name)
    }

    fn folder(&mut self, name: &str) -> Result<PathBuf> {
        let value = self.take(name);
        value
            .map(PathBuf::from)
            .with_context(|| format!("--{name} is missing"))
    }

    fn programs(&mut self) -> Result<&'static [&'static str]> {
        match self.take("of").as_deref() {
            Some("page") => Ok(crates::PAGE),
            Some("server") => Ok(crates::SERVER),
            _ => bail!("--of is page or server"),
        }
    }

    /// That of this computer unless it is said.
    fn arch(&mut self) -> Result<Arch> {
        let text = self.take("arch");
        let text = text.as_deref().unwrap_or(match env::consts::ARCH {
            "aarch64" => "arm64",
            _ => "x64",
        });
        Ok(text.parse::<Named>()?.0)
    }

    fn system(&mut self) -> Result<System> {
        let text = self.take("system");
        match text.as_deref().unwrap_or(env::consts::OS) {
            "windows" => Ok(System::Windows),
            "linux" => Ok(System::Linux),
            "macos" => Ok(System::Macos),
            other => bail!("there is no app for {other}"),
        }
    }

    fn cache(&mut self) -> PathBuf {
        let folder = self.take("cache").map(PathBuf::from);
        folder.unwrap_or_else(|| staging::repository().join("target/package-cache"))
    }

    fn order(&mut self) -> Result<Order> {
        Ok(Order {
            arch: self.arch()?,
            app: self.folder("app")?,
            engine: self.folder("engine")?,
            embed: self.folder("embed")?,
            webrtc: self.folder("webrtc")?,
            cache: self.cache(),
            out: self.folder("out")?,
        })
    }

    fn library(&mut self) -> Result<library::Order> {
        let arch = self.take("arch").context("--arch is missing")?;
        let ndk = self
            .take("ndk")
            .or_else(|| env::var("ANDROID_NDK_HOME").ok());
        Ok(library::Order {
            arch: arch.parse::<Named>()?.0,
            ndk: ndk
                .context("--ndk is missing, and ANDROID_NDK_HOME is not set")?
                .into(),
            profile: self.take("profile").unwrap_or_else(|| "phone".to_owned()),
            cache: self.cache(),
        })
    }

    fn phone(&mut self) -> Result<android::Order> {
        let kinds = [("arm64", "arm64-v8a"), ("x64", "x86_64")];
        let libraries = kinds.into_iter().filter_map(|(option, kind)| {
            let library = self.take(option)?;
            Some((kind, library.into()))
        });
        let libraries = libraries.collect();
        let sdk = self.take("sdk").or_else(|| env::var("ANDROID_HOME").ok());
        Ok(android::Order {
            libraries,
            sdk: sdk
                .context("--sdk is missing, and ANDROID_HOME is not set")?
                .into(),
            cache: self.cache(),
            out: self.folder("out")?,
        })
    }

    fn only_order(&mut self) -> Result<Order> {
        let order = self.order()?;
        self.end()?;
        Ok(order)
    }

    /// Something that nobody took is a mistake of whoever wrote the command.
    fn end(&self) -> Result<()> {
        match self.0.keys().next() {
            Some(name) => bail!("this command has no --{name}"),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn options(text: &str) -> Result<Options> {
        Options::read(text.split_whitespace().map(str::to_owned))
    }

    #[test]
    fn an_order_has_everything_or_is_none() {
        let whole = "--arch arm64 --app a --engine e --embed m --webrtc w --out o";
        let order = options(whole).unwrap().only_order().unwrap();
        assert_eq!(order.arch, Arch::Arm64);
        assert_eq!(order.out, Path::new("o"));

        for wrong in [
            "--arch arm64 --app a --engine e --embed m --webrtc w",
            "--arch riscv --app a --engine e --embed m --webrtc w --out o",
            "--app a --engine e --embed m --webrtc w --out o --sandbox s",
        ] {
            assert!(options(wrong).unwrap().only_order().is_err(), "{wrong}");
        }
    }

    #[test]
    fn options_come_in_pairs_and_once() {
        for wrong in ["app a", "--app", "--app a --app b"] {
            assert!(options(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn only_the_key_that_the_app_knows_signs_a_release() {
        let [ours, other] = [(); 2].map(|()| Signer::generate().unwrap());
        let public = ours.key().to_string();

        assert!(signer_for(&ours.secret(), &format!("{public}\n")).is_ok());
        assert!(signer_for(&other.secret(), &public).is_err());
        assert!(signer_for("no key", &public).is_err());
    }

    #[test]
    fn a_new_key_is_written_once_and_fits_the_public_one() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("key");

        let public = new_key(&file).unwrap();

        let secret = fs::read_to_string(&file).unwrap();
        assert_eq!(Signer::read(&secret).unwrap().key().to_string(), public);
        assert!(!public.contains(secret.trim()));
        assert!(new_key(&file).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), secret);
    }
}
