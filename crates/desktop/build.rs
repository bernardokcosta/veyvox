//! Gives the program for Windows its icon, version and manifest.

#[path = "../package/windows/resources.rs"]
mod resources;

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=../package/windows/resources.rs");
    resources::embed("Veyvox.exe", Some("../package/windows/app.manifest"))
}
