//! The window that helps.

use std::{cell::Cell, path::Path, rc::Rc, sync::Arc};

use blitz_shell::{BlitzShellEvent, BlitzShellProxy, WindowConfig};
use dioxus::prelude::*;
use dioxus_native::{
    DioxusNativeApplication, WindowAttributes, use_window,
    winit::{dpi::LogicalSize, window::WindowId},
};
use parking_lot::Mutex;
use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use tokio::sync::watch;
use veyvox_locale::{Catalog, Language};
use veyvox_native::{
    files::Files,
    page::{document, renderer},
    resources::Resources,
};
use veyvox_platform::{identity::NAME, instance::Instance};
use veyvox_ui::{Facts, RELEASES, Recovery, Remedy, Rescuer, Trouble, UpdateState};

use super::{Journal, Life, Pulse, note, now_ms, restart::Restart};
use crate::{
    clipboard::Clipboard,
    computer::open_link,
    update::Updater,
    window::{event_loop, icon},
};

const SIZE: LogicalSize<f64> = LogicalSize::new(640.0, 680.0);
const SETTINGS: &str = "settings";

/// What the window has in its hands.
struct Helper {
    facts: Facts,
    language: Language,
    updater: Rc<Updater>,
    /// `None` if there is none to be had, and then nothing is copied.
    clipboard: Option<Clipboard>,
    door: Door,
    /// What somebody chose to go on with.
    next: Rc<Cell<Option<Restart>>>,
    journal: Journal,
}

/// The way out of the window, from any thread.
#[derive(Clone)]
struct Door {
    proxy: BlitzShellProxy,
    window: Arc<Mutex<Option<WindowId>>>,
}

impl Door {
    fn leave(&self) {
        if let Some(window_id) = *self.window.lock() {
            self.proxy
                .send_event(BlitzShellEvent::CloseWindow { window_id });
        }
    }
}

impl Helper {
    fn go_on_with(&self, restart: Restart) {
        let is_without_card = self.journal.leave_recovery();
        self.next.set(Some(restart.without_card(is_without_card)));
        self.door.leave();
    }
}

impl Rescuer for Helper {
    fn facts(&self) -> Facts {
        self.facts.clone()
    }

    fn catalog(&self) -> Catalog {
        Catalog::load(self.language)
    }

    fn updates(&self) -> watch::Receiver<UpdateState> {
        self.updater.state()
    }

    fn update_trouble(&self) -> Option<String> {
        self.updater.trouble()
    }

    fn help(&self, remedy: Remedy) {
        match remedy {
            Remedy::Reload => self.go_on_with(Restart::usual(false)),
            Remedy::ChangeServer => self.go_on_with(Restart::choosing_server()),
            Remedy::Install => self.updater.install(),
            Remedy::Check => self.updater.look(),
            Remedy::OpenReleases => open_link(RELEASES),
            Remedy::Copy(text) => {
                if let Some(clipboard) = &self.clipboard {
                    clipboard.copy(text);
                }
            }
            Remedy::Quit => self.door.leave(),
        }
    }
}

/// Opens the window, and comes back when somebody chose something, with what to start then.
/// Needs a tokio runtime.
pub(crate) fn open(
    files: &Files,
    journal: &Journal,
    trouble: Trouble,
    resources: Resources,
    instance: Option<Instance>,
) -> anyhow::Result<Option<Restart>> {
    let event_loop = event_loop()?;
    let (proxy, events) = BlitzShellProxy::new(event_loop.create_proxy());
    let updater = Rc::new(Updater::new(files.folder()));
    let door = Door {
        proxy: proxy.clone(),
        window: Arc::default(),
    };
    updater.begin(false, {
        let door = door.clone();
        move || door.leave()
    });
    let next = Rc::<Cell<Option<Restart>>>::default();
    let language = language(files);
    let clipboard = Clipboard::open(true)
        .inspect_err(|error| tracing::warn!(%error, "nothing can be copied"))
        .ok();
    if let Some(clipboard) = &clipboard {
        blitz_shell::set_text_clipboard(Box::new(clipboard.clone()));
    }
    let helper = Rc::new(Helper {
        facts: Facts {
            trouble,
            detail: detail(trouble, files.folder()),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            way: updater.way(),
        },
        language,
        updater: Rc::clone(&updater),
        clipboard,
        door,
        next: Rc::clone(&next),
        journal: journal.clone(),
    });

    let page = VirtualDom::new(Page);
    page.provide_root_context(helper);
    page.provide_root_context(Life::new(journal.clone(), Pulse::default()));
    let attributes = WindowAttributes::default()
        .with_title(Catalog::load(language).get("native:recovery.windowTitle"))
        .with_surface_size(SIZE)
        .with_window_icon(icon());
    let window = WindowConfig::with_attributes(
        Box::new(document(page, resources, open_link)),
        renderer(None),
        attributes,
    );
    event_loop.run_app(DioxusNativeApplication::new(proxy, events, window))?;

    // It was this app until here: whoever starts it meanwhile finds this window.
    drop(instance);
    files.finish();
    if let Some(next) = next.take() {
        return Ok(Some(next));
    }
    Ok(updater.finish().map(Restart::updated))
}

/// The page, and what goes on behind it.
#[component]
fn Page() -> Element {
    let window = use_window();
    let helper = use_hook(|| {
        let helper = consume_context::<Rc<Helper>>();
        *helper.door.window.lock() = Some(window.id());
        helper
    });
    use_context_provider(|| helper as Rc<dyn Rescuer>);
    let life = use_hook(consume_context::<Life>);
    use_future(move || life.clone().go_on());
    rsx! {
        Recovery {}
    }
}

/// Says through the system that nothing helps, and where a new version is. For when there
/// was not even a window the last time.
pub(crate) fn give_up(files: &Files) {
    let texts = Catalog::load(language(files));
    let text = format!(
        "{}\n\n{}: {RELEASES}",
        texts.get("native:recovery.hintGeneric"),
        texts.get("native:recovery.openReleases"),
    );
    let answer = MessageDialog::new()
        .set_level(MessageLevel::Error)
        .set_title(NAME)
        .set_description(text)
        .set_buttons(MessageButtons::OkCancel)
        .show();
    if answer == MessageDialogResult::Ok {
        open_link(RELEASES);
    }
}

/// What to tell whoever helps, besides the name of the trouble.
fn detail(trouble: Trouble, folder: &Path) -> String {
    let known = match trouble {
        // Whoever stopped answering wrote nothing.
        Trouble::Stuck => None,
        _ => note::last(folder, now_ms()),
    };
    known.unwrap_or_else(|| "no details".to_owned())
}

/// The language that was chosen, or that of the computer. The rest of the settings may be
/// anything.
fn language(files: &Files) -> Language {
    files
        .read(SETTINGS)
        .and_then(|kept| {
            let kept: serde_json::Value = serde_json::from_str(&kept).ok()?;
            Language::from_tag(kept.get("language")?.as_str()?)
        })
        .unwrap_or_else(|| Language::best_of(sys_locale::get_locales()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_language_is_known_whatever_else_is_damaged() {
        let folder = tempfile::tempdir().unwrap();
        let files = Files::open(folder.path()).unwrap();
        let of_computer = Language::best_of(sys_locale::get_locales());
        assert_eq!(language(&files), of_computer);

        let settings = folder.path().join("settings.json");
        std::fs::write(&settings, r#"{"language":"pt","scale":"nonsense"}"#).unwrap();
        assert_eq!(language(&files), Language::Pt);
        std::fs::write(&settings, r#"{"language":7}"#).unwrap();
        assert_eq!(language(&files), of_computer);
    }
}
