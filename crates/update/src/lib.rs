//! What a release of the app says about itself, and how the app knows that it is genuine.
//!
//! A release has a file [`MANIFEST`], which lists its packages, and [`SIGNATURE`], which
//! only who has the private key can make. The app takes nothing that is not in a list with
//! a good signature, so whoever can change the files of a release, or what a network
//! delivers, still cannot put a program on somebody's computer.

mod manifest;
mod signature;
mod version;

pub use self::{
    manifest::{Arch, Digest, Kind, Manifest, Package, System},
    signature::{Forged, Key, Signer, Unusable},
    version::{NoVersion, Version},
};

/// The name of the list in a release.
pub const MANIFEST: &str = "veyvox-update.json";
/// The version of CEF that shows games and players in this version of the app. A release has
/// it as [`Kind::Engine`], and the app keeps it under this name for as long as it is the same.
pub const ENGINE: &str = "158.0.7";
/// The name of its signature.
pub const SIGNATURE: &str = "veyvox-update.json.sig";
