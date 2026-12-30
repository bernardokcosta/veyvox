//! The windows of the system in which somebody chooses files.

use std::{path::PathBuf, sync::Arc};

use dioxus_native::winit::window::Window;
use parking_lot::Mutex;
use rfd::AsyncFileDialog;
use veyvox_ui::Wanted;

/// Asks for files and places.
#[derive(Default)]
pub(crate) struct Dialogs {
    /// They stay in front of this.
    pub(crate) window: Arc<Mutex<Option<Arc<dyn Window>>>>,
    /// What is chosen instead when nobody is there to do it.
    #[cfg(feature = "stage")]
    pub(crate) choices: Option<Choices>,
}

/// What a script chooses.
#[cfg(feature = "stage")]
pub(crate) struct Choices {
    pub(crate) files: Vec<PathBuf>,
    pub(crate) folder: PathBuf,
}

impl Dialogs {
    pub(crate) fn belong_to(&self, window: Arc<dyn Window>) {
        *self.window.lock() = Some(window);
    }

    pub(crate) fn window(&self) -> Option<Arc<dyn Window>> {
        self.window.lock().clone()
    }

    pub(crate) fn forget_window(&self) {
        *self.window.lock() = None;
    }

    fn dialog(&self) -> AsyncFileDialog {
        let dialog = AsyncFileDialog::new();
        match &*self.window.lock() {
            Some(window) => dialog.set_parent(window),
            None => dialog,
        }
    }

    /// What a script chose.
    #[cfg(feature = "stage")]
    fn chosen(&self) -> Option<Vec<PathBuf>> {
        self.choices.as_ref().map(|choices| choices.files.clone())
    }

    #[cfg(not(feature = "stage"))]
    #[expect(clippy::unused_self, reason = "a script would choose here")]
    const fn chosen(&self) -> Option<Vec<PathBuf>> {
        None
    }

    /// Files to open. None if somebody thought better of it.
    pub(crate) fn files(&self) -> impl Future<Output = Vec<PathBuf>> + use<> {
        let chosen = self.chosen();
        let dialog = chosen.is_none().then(|| self.dialog().pick_files());
        async move {
            match dialog {
                Some(dialog) => {
                    let files = dialog.await.unwrap_or_default();
                    files.iter().map(|file| file.path().to_owned()).collect()
                }
                None => chosen.unwrap_or_default(),
            }
        }
    }

    /// One file of a kind. None if somebody thought better of it.
    pub(crate) fn file(&self, wanted: Wanted) -> impl Future<Output = Option<PathBuf>> + use<> {
        #[cfg(feature = "stage")]
        let chosen = self
            .choices
            .as_ref()
            .map(|choices| choices.files.first().cloned());
        #[cfg(not(feature = "stage"))]
        let chosen = None::<Option<PathBuf>>;
        let dialog = chosen.is_none().then(|| {
            let endings = endings(wanted);
            let name = format!("*.{}", endings.join(", *."));
            self.dialog().add_filter(name, endings).pick_file()
        });
        async move {
            match dialog {
                Some(dialog) => dialog.await.map(|file| file.path().to_owned()),
                None => chosen.flatten(),
            }
        }
    }

    /// Where to save a file that is called like this.
    pub(crate) fn place(&self, name: &str) -> impl Future<Output = Option<PathBuf>> + use<> {
        #[cfg(feature = "stage")]
        let chosen = self
            .choices
            .as_ref()
            .map(|choices| choices.folder.join(name));
        #[cfg(not(feature = "stage"))]
        let chosen = None::<PathBuf>;
        let dialog = chosen
            .is_none()
            .then(|| self.dialog().set_file_name(name).save_file());
        async move {
            match dialog {
                Some(dialog) => dialog.await.map(|file| file.path().to_owned()),
                None => chosen,
            }
        }
    }
}

/// How files of a kind end.
const fn endings(wanted: Wanted) -> &'static [&'static str] {
    match wanted {
        Wanted::Picture => &["png", "jpg", "jpeg", "webp", "gif"],
        Wanted::Sound => &[
            "mp3", "wav", "ogg", "oga", "opus", "m4a", "aac", "flac", "webm",
        ],
    }
}
