//! Gives the program for Windows an icon and a name: it makes sound, so the volume mixer
//! shows it.

#[path = "../package/windows/resources.rs"]
mod resources;

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=../package/windows/resources.rs");
    resources::embed("veyvox-embed.dll", None)
}
