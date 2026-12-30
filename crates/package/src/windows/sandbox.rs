//! Installs, updates and removes for real, but inside of a folder: see `SANDBOX` in
//! `windows/installer.nsi`. These tests download NSIS, so they only run when asked for:
//! `cargo test -p veyvox-package sandbox -- --ignored --test-threads=1`.

use std::{
    env, fs,
    os::windows::fs::OpenOptionsExt as _,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::LazyLock,
    thread::{self, sleep},
    time::{Duration, Instant},
};

use tempfile::TempDir;
use veyvox_update::Arch;

use super::{MAKENSIS, NSIS, setup};
use crate::staging::{repository, testing};

const INSTALL: &str = r"Software\c4818aeb-6375-597e-82db-de155b352418";
const UNINSTALL: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Uninstall\c4818aeb-6375-597e-82db-de155b352418";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const LINKS: &str = r"Software\Classes\veyvox\shell\open\command";
/// Makes a copy of these tests wait, as an app that runs.
const WAITS: &str = "VEYVOX_PACKAGE_TEST_WAITS";

/// Two programs that need seconds to be compressed are made once. Every test gets a sandbox
/// that is empty, at the place that they were made for.
static SANDBOX: LazyLock<Made> = LazyLock::new(Made::new);

struct Made {
    folder: TempDir,
    installer: PathBuf,
}

impl Made {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let mut order = testing::order(folder.path(), Arch::X64);
        order.cache = env::var_os("VEYVOX_PACKAGE_CACHE")
            .map_or_else(|| repository().join("target/package-cache"), PathBuf::from);
        let runtime = folder.path().join("runtime");
        fs::create_dir(&runtime).unwrap();
        for name in super::RUNTIME {
            fs::write(runtime.join(name), name).unwrap();
        }
        let sandbox = folder.path().join("sandbox");
        let installer = setup(&order, &runtime, Some(&sandbox)).unwrap();

        let tool = folder.path().join("registry.exe");
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("windows/tests/registry.nsi");
        let made = Command::new(NSIS.unpack(&order.cache).unwrap().join(MAKENSIS))
            .args(["-V1", "-WX"])
            .arg(format!("-DOUT={}", tool.display()))
            .arg(format!("-DSANDBOX={}", sandbox.display()))
            .arg(script)
            .status()
            .unwrap();
        assert!(made.success());
        Self { folder, installer }
    }
}

struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    fn new() -> Self {
        let root = SANDBOX.folder.path().join("sandbox");
        _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("temp")).unwrap();
        Self { root }
    }

    /// Runs one of the programs with nothing of this computer in reach.
    fn run(&self, program: &Path, arguments: &[&str]) -> i32 {
        let mut command = Command::new(program);
        command
            .env("TEMP", self.root.join("temp"))
            .env("TMP", self.root.join("temp"));
        for argument in arguments {
            // As they are: NSIS reads what follows `_?=` with its spaces.
            std::os::windows::process::CommandExt::raw_arg(&mut command, argument);
        }
        command.status().unwrap().code().unwrap()
    }

    fn install(&self, arguments: &[&str]) -> i32 {
        self.run(&SANDBOX.installer, &[&["/S"], arguments].concat())
    }

    fn uninstall(&self, folder: &str, arguments: &[&str]) -> i32 {
        let folder = self.path(folder);
        let place = format!("_?={}", folder.display());
        // As the installers of Electron do it: a program that runs cannot remove itself.
        let program = self.root.join("temp/old-uninstaller.exe");
        fs::copy(folder.join("Uninstall Veyvox.exe"), &program).unwrap();
        self.run(&program, &[&["/S"], arguments, &[place.as_str()]].concat())
    }

    fn registry(&self, question: [&str; 5]) -> i32 {
        let text = question.join("\r\n") + "\r\n";
        let text: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        fs::write(self.root.join("question.txt"), text).unwrap();
        self.run(&SANDBOX.folder.path().join("registry.exe"), &[])
    }

    fn set(&self, root: &str, key: &str, name: &str, value: &str) {
        assert_eq!(self.registry(["set", root, key, name, value]), 0);
    }

    fn get(&self, root: &str, key: &str, name: &str) -> Option<String> {
        match self.registry(["get", root, key, name, ""]) {
            0 => {
                let text = fs::read(self.root.join("answer.txt")).unwrap();
                let (letters, _) = text.as_chunks::<2>();
                let letters: Vec<_> = letters.iter().map(|it| u16::from_le_bytes(*it)).collect();
                Some(String::from_utf16(&letters).unwrap())
            }
            2 => None,
            code => panic!("the registry said {code}"),
        }
    }

    fn path(&self, path: &str) -> PathBuf {
        self.root.join(path)
    }

    fn has(&self, path: &str) -> bool {
        self.path(path).exists()
    }

    fn write(&self, path: &str) {
        fs::create_dir_all(self.path(path).parent().unwrap()).unwrap();
        fs::write(self.path(path), "old").unwrap();
    }

    /// An app of Electron, as its installer left it, with something of its owner.
    fn put_electron(&self, folder: &str, name: &str) -> String {
        for file in [
            &format!("{name}.exe"),
            &format!("Uninstall {name}.exe"),
            r"resources\app.asar",
            r"resources\app-update.yml",
            r"locales\pt-BR.pak",
            "electron_wer.dll",
            "ffmpeg.dll",
            "icudtl.dat",
            "uninstallerIcon.ico",
            "notes of somebody.txt",
        ] {
            self.write(&format!(r"{folder}\{file}"));
        }
        let home = self.path(folder).display().to_string();
        self.set("HKCU", INSTALL, "InstallLocation", &home);
        self.set("HKCU", INSTALL, "ShortcutName", name);
        self.set("HKCU", INSTALL, "KeepShortcuts", "true");
        home
    }

    fn assert_installed(&self, folder: &str) {
        for file in [
            "Veyvox.exe",
            "veyvox-call.exe",
            "veyvox-embed.dll",
            "vcruntime140.dll",
            "LICENSE.txt",
            "Uninstall Veyvox.exe",
        ] {
            assert!(self.has(&format!(r"{folder}\{file}")), "{file}");
        }
        let app = fs::read_to_string(self.path(&format!(r"{folder}\Veyvox.exe"))).unwrap();
        assert_eq!(app, "the app");
        assert!(!self.has(&format!(r"{folder}\veyvox-incoming")));
    }

    /// Whether the shortcut leads to the app in this folder and carries its id.
    fn assert_link(&self, link: &str, folder: &str) {
        let bytes = fs::read(self.path(link)).unwrap();
        let has = |text: &str| {
            let text: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
            bytes.windows(text.len()).any(|it| it == text)
        };
        assert!(has(&format!(r"{folder}\Veyvox.exe")), "{link}");
        assert!(has("io.github.bernardokcosta.veyvox"), "{link} has no id");
    }
}

/// A program that runs until it is ended.
struct Running(Child);

impl Running {
    fn start(program: &Path) -> Self {
        fs::create_dir_all(program.parent().unwrap()).unwrap();
        fs::copy(env::current_exe().unwrap(), program).unwrap();
        let child = Command::new(program)
            .args(["--exact", "windows::sandbox::waits", "--ignored"])
            .env(WAITS, "1")
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        // It is there once the system has started it.
        sleep(Duration::from_millis(500));
        Self(child)
    }

    fn runs(&mut self) -> bool {
        self.0.try_wait().unwrap().is_none()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        _ = self.0.kill();
        _ = self.0.wait();
    }
}

#[test]
#[ignore = "the app that runs in other tests"]
fn waits() {
    if env::var_os(WAITS).is_some() {
        sleep(Duration::from_mins(1));
    }
}

#[test]
#[ignore = "downloads NSIS"]
fn somebody_installs_it_and_removes_it_again() {
    let sandbox = Sandbox::new();
    let home = r"programs\user\Veyvox";

    assert_eq!(sandbox.install(&[]), 0);

    sandbox.assert_installed(home);
    sandbox.assert_link(r"links\user\desktop\Veyvox.lnk", home);
    sandbox.assert_link(r"links\user\menu\Veyvox.lnk", home);
    let place = sandbox.path(home).display().to_string();
    assert_eq!(
        sandbox.get("HKCU", INSTALL, "InstallLocation"),
        Some(place.clone())
    );
    assert_eq!(
        sandbox.get("HKCU", UNINSTALL, "QuietUninstallString"),
        Some(format!("\"{place}\\Uninstall Veyvox.exe\" /currentuser /S"))
    );
    assert_eq!(sandbox.get("HKLM", INSTALL, "InstallLocation"), None);
    assert!(!sandbox.has("started.txt"));

    let own = format!("\"{place}\\Veyvox.exe\"");
    sandbox.set("HKCU", RUN, "Veyvox", &format!("{own} --hidden"));
    sandbox.set("HKCU", LINKS, "", &format!("{own} \"%1\""));
    sandbox.set("HKCU", RUN, "Other", "\"C:\\other.exe\"");
    sandbox.write(&format!(r"{home}\notes of somebody.txt"));
    assert_eq!(sandbox.uninstall(home, &["/currentuser"]), 0);

    assert!(!sandbox.has(&format!(r"{home}\Veyvox.exe")));
    assert!(sandbox.has(&format!(r"{home}\notes of somebody.txt")));
    assert!(!sandbox.has(r"links\user\desktop\Veyvox.lnk"));
    assert!(!sandbox.has(r"links\user\menu\Veyvox.lnk"));
    for (key, name) in [
        (INSTALL, "InstallLocation"),
        (UNINSTALL, "DisplayName"),
        (RUN, "Veyvox"),
        (LINKS, ""),
    ] {
        assert_eq!(sandbox.get("HKCU", key, name), None, "{key} {name}");
    }
    assert!(sandbox.get("HKCU", RUN, "Other").is_some());
}

#[test]
#[ignore = "downloads NSIS"]
fn the_app_of_1_18_becomes_this_one_with_everything_that_led_to_it() {
    let sandbox = Sandbox::new();
    let (old, new) = (r"programs\user\Backspace Fork", r"programs\user\Veyvox");
    let place = sandbox.put_electron(old, "Backspace Fork");
    let command = format!("\"{place}\\Backspace Fork.exe\"");
    sandbox.set(
        "HKCU",
        RUN,
        "Backspace Fork",
        &format!("{command} --hidden"),
    );
    sandbox.set("HKCU", LINKS, "", "\"C:\\other.exe\" \"%1\"");
    // Its owner removed the one in the menu.
    sandbox.write(r"links\user\desktop\Backspace Fork.lnk");
    sandbox.write(r"links\pinned\Backspace Fork.lnk");

    assert_eq!(sandbox.install(&["--updated", "--force-run"]), 0);

    sandbox.assert_installed(new);
    let left: Vec<_> = fs::read_dir(sandbox.path(old)).unwrap().collect();
    assert_eq!(left.len(), 1, "only the notes stay: {left:?}");
    sandbox.assert_link(r"links\user\desktop\Veyvox.lnk", new);
    assert!(!sandbox.has(r"links\user\desktop\Backspace Fork.lnk"));
    assert!(!sandbox.has(r"links\user\menu\Veyvox.lnk"));
    sandbox.assert_link(r"links\pinned\Backspace Fork.lnk", new);
    let program = sandbox.path(&format!(r"{new}\Veyvox.exe"));
    assert_eq!(
        sandbox.get("HKCU", RUN, "Backspace Fork"),
        Some(format!("\"{}\" --hidden", program.display()))
    );
    assert!(
        sandbox
            .get("HKCU", LINKS, "")
            .unwrap()
            .contains("other.exe")
    );
    let started = fs::read_to_string(sandbox.path("started.txt")).unwrap();
    assert_eq!(Path::new(&started), program);
}

#[test]
#[ignore = "downloads NSIS"]
fn an_update_ends_the_app_and_no_other_of_the_same_name() {
    let sandbox = Sandbox::new();
    let home = r"programs\user\Veyvox";
    sandbox.put_electron(home, "Veyvox");
    let mut own = Running::start(&sandbox.path(&format!(r"{home}\Veyvox.exe")));
    let mut other = Running::start(&sandbox.path(r"elsewhere\Veyvox.exe"));

    assert_eq!(sandbox.install(&["--updated"]), 0);

    assert!(!own.runs());
    assert!(other.runs());
    sandbox.assert_installed(home);
    for gone in [
        "resources",
        "locales",
        "electron_wer.dll",
        "ffmpeg.dll",
        "uninstallerIcon.ico",
    ] {
        assert!(!sandbox.has(&format!(r"{home}\{gone}")), "{gone}");
    }
    assert!(sandbox.has(&format!(r"{home}\notes of somebody.txt")));
    assert!(!sandbox.has("started.txt"), "nobody asked for it");
}

#[test]
#[ignore = "downloads NSIS"]
fn one_for_everybody_takes_the_place_of_that_of_one_person() {
    let sandbox = Sandbox::new();
    let (own, all) = (r"programs\user\Veyvox", r"programs\all\Veyvox");
    assert_eq!(sandbox.install(&[]), 0);

    assert_eq!(sandbox.install(&["/allusers"]), 0);

    sandbox.assert_installed(all);
    assert!(!sandbox.has(own));
    assert_eq!(sandbox.get("HKCU", INSTALL, "InstallLocation"), None);
    sandbox.assert_link(r"links\all\desktop\Veyvox.lnk", all);
    // The next update finds it there without being told.
    assert_eq!(sandbox.install(&["--updated"]), 0);
    assert!(!sandbox.has(own));

    assert_eq!(sandbox.uninstall(all, &["/allusers"]), 0);
    assert!(!sandbox.has(all));
    assert_eq!(sandbox.get("HKLM", UNINSTALL, "DisplayName"), None);
}

/// Scanners for viruses do that to files that are new.
#[test]
#[ignore = "downloads NSIS"]
fn a_file_that_is_held_for_a_moment_is_removed_all_the_same() {
    let sandbox = Sandbox::new();
    let own = r"programs\user\Veyvox";
    assert_eq!(sandbox.install(&[]), 0);
    // It goes after the app itself.
    let engine = sandbox.path(&format!(r"{own}\veyvox-call.exe"));
    let held = fs::OpenOptions::new().read(true).share_mode(0).open(engine);
    let held = held.unwrap();
    let app = sandbox.path(&format!(r"{own}\Veyvox.exe"));
    let holder = thread::spawn(move || {
        let begin = Instant::now();
        while app.exists() && begin.elapsed() < Duration::from_secs(60) {
            sleep(Duration::from_millis(10));
        }
        sleep(Duration::from_millis(300));
        drop(held);
    });

    assert_eq!(sandbox.install(&["/allusers"]), 0);

    holder.join().unwrap();
    assert!(!sandbox.has(own));
}

/// How an older version takes the place of this one: its installer runs this uninstaller.
#[test]
#[ignore = "downloads NSIS"]
fn an_uninstaller_that_an_installer_runs_leaves_what_leads_to_the_app() {
    let sandbox = Sandbox::new();
    let home = r"programs\user\Veyvox";
    assert_eq!(sandbox.install(&[]), 0);
    sandbox.set("HKCU", RUN, "Veyvox", "\"C:\\x\\Veyvox.exe\"");

    let arguments = [
        "/KEEP_APP_DATA",
        "/currentuser",
        "--keep-shortcuts",
        "--updated",
    ];
    assert_eq!(sandbox.uninstall(home, &arguments), 0);

    assert!(!sandbox.has(home));
    assert!(sandbox.has(r"links\user\desktop\Veyvox.lnk"));
    assert!(sandbox.get("HKCU", RUN, "Veyvox").is_some());
}

#[test]
#[ignore = "downloads NSIS"]
fn a_file_that_nobody_can_replace_is_an_error_that_the_next_try_puts_right() {
    let sandbox = Sandbox::new();
    let home = r"programs\user\Veyvox";
    assert_eq!(sandbox.install(&[]), 0);
    let engine = sandbox.path(&format!(r"{home}\veyvox-call.exe"));
    // Not even shared with who wants to rename it.
    let held = fs::OpenOptions::new().read(true).share_mode(0).open(engine);

    assert_eq!(sandbox.install(&["--updated"]), 1);

    drop(held.unwrap());
    assert_eq!(sandbox.install(&["--updated"]), 0);
    sandbox.assert_installed(home);
}
