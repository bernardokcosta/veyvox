//! What Windows shows of a program: its icon, name and version. The build scripts of the
//! app and of its call engine include this file.

use std::{env, io};

/// Beside the crates that use this.
const ICON: &str = "../../packages/desktop/build/icon.ico";

/// Puts them into the program, which is called `file` where it is installed. Does nothing
/// for other systems.
///
/// # Errors
///
/// If the resource compiler of the Windows SDK is missing or refuses them.
pub(crate) fn embed(file: &str, manifest: Option<&str>) -> io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return Ok(());
    }
    println!("cargo:rerun-if-changed={ICON}");
    let mut resources = winresource::WindowsResource::new();
    resources
        .set_icon(ICON)
        // The Task Manager and the volume mixer show it.
        .set("FileDescription", "Veyvox")
        .set("ProductName", "Veyvox")
        .set("InternalName", file)
        .set("OriginalFilename", file)
        .set("LegalCopyright", "AGPL-3.0-only");
    if let Some(manifest) = manifest {
        println!("cargo:rerun-if-changed={manifest}");
        resources.set_manifest_file(manifest);
    }
    resources.compile()
}
