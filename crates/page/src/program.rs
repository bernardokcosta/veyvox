//! The program of the page: WebAssembly, and what binds it to a browser.

use std::{
    env,
    fs::{self, OpenOptions},
    io::Write as _,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context as _, Result, ensure};
use serde_json::Value;
use wasm_bindgen_cli_support::Bindgen;

const TARGET: &str = "wasm32-unknown-unknown";
/// See the workspace's `Cargo.toml`: a small one, and one that is built sooner.
const PROFILES: [&str; 2] = ["page", "page-fast"];
/// Small and fast: it has 10 ms for 10 ms of sound.
const VOICE_PROFILE: &str = "game-engine";
/// It works on several numbers at once. Every browser can since March 2023.
const VECTORS: &[&str] = &[
    "--config",
    "target.wasm32-unknown-unknown.rustflags=['-Ctarget-feature=+simd128']",
];
/// Starts it as soon as it is loaded. A worker gets from the page what that compiled already.
const START: &str = r"
if (typeof document === 'undefined') {
    self.onmessage = ({ data }) => {
        self.onmessage = null;
        __wbg_init({ module_or_path: data });
    };
} else {
    __wbg_init({ module_or_path: new URL('page_bg.wasm', import.meta.url) });
}
";

/// Builds it and writes `page.js`, `page_bg.wasm` and what they need into `out`.
pub(crate) fn build(is_fast: bool, out: &Path) -> Result<()> {
    let program = cargo("veyvox-web", PROFILES[usize::from(is_fast)], &[])?;
    Bindgen::new()
        .input_path(program)
        .out_name("page")
        .typescript(false)
        // A third of the file, only for who looks for errors in it.
        .remove_name_section(!is_fast)
        .remove_producers_section(!is_fast)
        .web(true)?
        .generate(out)?;
    let mut page = OpenOptions::new().append(true).open(out.join("page.js"))?;
    page.write_all(START.as_bytes())?;
    Ok(())
}

/// Builds the program for the thread of the sound, and gives it.
pub(crate) fn voice() -> Result<Vec<u8>> {
    let program = cargo("veyvox-worklet", VOICE_PROFILE, VECTORS)?;
    fs::read(&program).with_context(|| program.display().to_string())
}

/// Lets cargo build something, and says where it is.
fn cargo(package: &str, profile: &str, more: &[&str]) -> Result<PathBuf> {
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut command = Command::new(cargo);
    command
        .args(["build", "--package", package, "--target", TARGET])
        .args(["--profile", profile])
        .args(more)
        .args(["--message-format", "json-render-diagnostics"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .stderr(std::process::Stdio::inherit());
    let output = command.output().context("cargo did not start")?;
    ensure!(output.status.success(), "{package} was not built");

    built(&output.stdout, package).with_context(|| format!("cargo built nothing for {package}"))
}

/// Where cargo says that the program is.
fn built(messages: &[u8], package: &str) -> Option<PathBuf> {
    let messages = messages
        .split(|byte| *byte == b'\n')
        .filter_map(|line| serde_json::from_slice::<Value>(line).ok());
    // The names of libraries have no `-`.
    let of_package = |message: &Value| {
        let name = message["target"]["name"].as_str();
        name.is_some_and(|name| name.replace('_', "-") == package)
    };
    messages
        .filter(of_package)
        .flat_map(|message| message["filenames"].as_array().cloned().unwrap_or_default())
        .filter_map(|file| file.as_str().map(PathBuf::from))
        .find(|file| file.extension().is_some_and(|it| it == "wasm"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_is_where_cargo_says() {
        let messages = br#"{"reason":"compiler-artifact","target":{"name":"veyvox_ui"},"filenames":["/out/ui.rlib"]}
{"reason":"compiler-artifact","target":{"name":"veyvox-web"},"filenames":["/out/veyvox-web.wasm"]}
{"reason":"compiler-artifact","target":{"name":"veyvox_worklet"},"filenames":["/out/worklet.wasm"]}
{"reason":"build-finished","success":true}
"#;

        let place = |package| built(messages, package);
        assert_eq!(place("veyvox-web"), Some("/out/veyvox-web.wasm".into()));
        assert_eq!(place("veyvox-worklet"), Some("/out/worklet.wasm".into()));
        assert_eq!(place("veyvox-ui"), None);
    }
}
