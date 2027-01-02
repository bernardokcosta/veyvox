//! What shows games and players, from the release that this app is of.

use std::{fs::File, path::Path};

use reqwest::Url;
use tokio::{sync::watch, task::spawn_blocking};
use veyvox_update::{Arch, Key, Kind, System, Version};

use super::{Release, Source, Trouble, store::Store, trusted};

/// Every release, also those before the newest.
pub(super) const RELEASES: &str = "https://github.com/bernardokcosta/veyvox/releases/download/";

/// Where the engine for pages is.
#[derive(Debug, Clone)]
pub(crate) struct EngineSource {
    pub(crate) address: Option<Url>,
    pub(crate) key: Option<Key>,
    /// The version of this app.
    pub(crate) own: Option<Version>,
    pub(crate) computer: Option<(System, Arch)>,
}

impl EngineSource {
    /// That of this app.
    pub(crate) fn here() -> Self {
        Self {
            address: address(),
            key: trusted(),
            own: env!("CARGO_PKG_VERSION").parse().ok(),
            computer: System::here().zip(Arch::here()),
        }
    }

    /// Brings the engine into a folder of its own, and opens it. `None` if there is none for
    /// this app, or nobody could tell whether it is genuine. `came` hears how much of how
    /// much is here.
    ///
    /// # Errors
    ///
    /// [`Trouble`] if it cannot be had now.
    pub(crate) async fn load(
        &self,
        folder: &Path,
        came: impl Fn(u64, u64),
    ) -> Result<Option<File>, Trouble> {
        let (Some(address), Some(key), Some(own), Some((system, arch))) =
            (&self.address, &self.key, self.own, self.computer)
        else {
            return Ok(None);
        };
        let source = Source::new(address.clone())?;
        let list = match source.release(Some(key)).await {
            Ok(Release::Signed(list)) => list,
            Ok(Release::Rumour(_) | Release::Unlisted) => return Ok(None),
            Err(trouble) => return none_if_missing(trouble),
        };
        let package = list.package(system, arch, Kind::Engine);
        // An old list has a good signature too.
        let Some(package) = package.filter(|_| list.version == own) else {
            return Ok(None);
        };
        let store = Store::new(folder.to_owned());
        let (tell, mut received) = watch::channel(0);
        came(0, package.size);
        let mut loading = std::pin::pin!(source.load(package, &store, &tell));
        let loaded = loop {
            tokio::select! {
                loaded = &mut loading => break loaded,
                Ok(()) = received.changed() => came(*received.borrow_and_update(), package.size),
            }
        };
        if let Err(trouble) = loaded {
            return none_if_missing(trouble);
        }
        let (store, package) = (store.clone(), package.clone());
        let file = spawn_blocking(move || store.take(&package));
        file.await.map_err(std::io::Error::other)?.map(Some)
    }
}

fn none_if_missing(trouble: Trouble) -> Result<Option<File>, Trouble> {
    const NOT_FOUND: u16 = 404;
    match trouble {
        Trouble::Status(NOT_FOUND) => Ok(None),
        trouble => Err(trouble),
    }
}

fn address() -> Option<Url> {
    #[cfg(debug_assertions)]
    if super::is_elsewhere() {
        return super::address();
    }
    let version = env!("CARGO_PKG_VERSION");
    format!("{RELEASES}v{version}/").parse().ok()
}
