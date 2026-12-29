//! Whether the app starts with the computer.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::task::spawn_blocking;
use veyvox_native::files::Files;
use veyvox_platform::{autostart, identity::Identity};
use veyvox_ui::Autostart;

/// Its name among the things that are kept.
const NAME: &str = "autostart";

/// What not every system writes down.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Kept {
    is_hidden: bool,
}

/// How a choice from elsewhere is kept: name and text.
pub(crate) fn adopted(is_hidden: bool) -> Option<(String, String)> {
    let text = serde_json::to_string(&Kept { is_hidden }).ok()?;
    Some((NAME.to_owned(), text))
}

/// The place where the system keeps it.
#[derive(Clone)]
pub(super) struct Switch {
    entries: Arc<autostart::Autostart>,
    files: Files,
}

impl Switch {
    /// `None` where the app cannot start itself.
    pub(super) fn new(identity: &Identity, files: Files) -> Option<Self> {
        let entries = Arc::new(autostart::Autostart::new(identity)?);
        Some(Self { entries, files })
    }

    /// An entry of an older version leads to this one from now on.
    pub(super) fn renew(&self) {
        let entries = Arc::clone(&self.entries);
        spawn_blocking(move || entries.renew());
    }

    /// Whether the window stays away when the computer starts the app.
    #[cfg(target_os = "macos")]
    pub(super) fn is_hidden(&self) -> bool {
        is_hidden(None, &self.files)
    }

    pub(super) async fn read(self) -> Option<Autostart> {
        spawn_blocking(move || {
            let entry = self.entries.read();
            Autostart {
                is_on: entry.is_on,
                is_hidden: is_hidden(entry.is_hidden, &self.files),
            }
        })
        .await
        .ok()
    }

    /// Changes it, and says how it is then.
    pub(super) async fn write(self, wanted: Autostart) -> Option<Autostart> {
        let this = self.clone();
        let written = spawn_blocking(move || {
            this.entries.write(wanted.is_on, wanted.is_hidden)?;
            if let Some((name, text)) = adopted(wanted.is_hidden) {
                this.files.write(&name, text);
                this.files.finish();
            }
            Ok::<_, autostart::AutostartError>(())
        });
        match written.await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                tracing::error!(%error, "the start with the computer stays as it was");
            }
            Err(error) => tracing::error!(%error, "the start with the computer was not changed"),
        }
        self.read().await
    }
}

/// The system knows it best. After that whoever chose it, and at first it is.
fn is_hidden(entry: Option<bool>, files: &Files) -> bool {
    entry
        .or_else(|| {
            let kept: Kept = serde_json::from_str(&files.read(NAME)?).ok()?;
            Some(kept.is_hidden)
        })
        .unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_knows_best_how_the_app_starts() {
        let folder = tempfile::tempdir().unwrap();
        let files = Files::open(folder.path()).unwrap();
        assert!(is_hidden(None, &files));

        let (name, text) = adopted(false).unwrap();
        files.write(&name, text);
        files.finish();

        assert!(!is_hidden(None, &files));
        assert!(is_hidden(Some(true), &files));
    }
}
