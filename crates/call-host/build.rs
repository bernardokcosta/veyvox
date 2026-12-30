//! Gives the program for Windows an icon and a name: it is the one that makes the sound, so
//! the volume mixer shows it. Lets it start where Media Foundation is missing.

#[path = "../package/windows/resources.rs"]
mod resources;

/// Loaded when they are first used, see `use_media` in `veyvox-video`.
const LATE: [&str; 3] = ["mf.dll", "mfplat.dll", "mfreadwrite.dll"];

fn main() -> std::io::Result<()> {
    if std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc") {
        println!("cargo:rustc-link-arg-bins=delayimp.lib");
        for part in LATE {
            println!("cargo:rustc-link-arg-bins=/DELAYLOAD:{part}");
        }
    }
    println!("cargo:rerun-if-changed=../package/windows/resources.rs");
    resources::embed("veyvox-call.exe", None)
}
