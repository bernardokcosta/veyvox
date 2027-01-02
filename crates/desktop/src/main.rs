//! The app for Windows, macOS and Linux: a window around [`veyvox_ui`], and what that needs
//! from the computer. See `docs/systems/clients.md`.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod adoption;
mod clipboard;
mod computer;
mod detector;
mod dialogs;
mod files;
mod keychain;
mod pages;
mod programs;
mod recovery;
mod shell;
#[cfg(feature = "stage")]
mod stage;
mod system;
mod update;
mod window;

use std::{
    ffi::OsStr,
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, ensure};
use reqwest::Client;
use tokio::runtime::Runtime;
use tracing_subscriber::{
    EnvFilter, Layer as _, layer::SubscriberExt as _, util::SubscriberInitExt as _,
};
use veyvox_native::{
    attachments::Attachments, files::Files, resources::Resources, sounds::Sounds, troubles::Told,
};
use veyvox_platform::{
    identity::Identity,
    instance::{Claim, Instance},
    registration,
};
use veyvox_ui::Trouble;

use crate::{
    clipboard::Clipboard,
    computer::Computer,
    dialogs::Dialogs,
    keychain::Keychain,
    pages::Shelf,
    recovery::{Journal, Restart, Way},
    shell::Grip,
    system::{Start, System},
    update::Updater,
    window::Programs,
};

/// Where to keep everything instead of the usual place, for tests and second profiles.
const FOLDER: &str = "VEYVOX_DESKTOP_DATA";
/// How long something may still go on in the background when the app ends.
const LAST_WORK: Duration = Duration::from_secs(5);

fn main() -> anyhow::Result<()> {
    let shown = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
    tracing_subscriber::registry()
        .with(tracing_subscriber::fmt::layer().with_filter(shown))
        .with(Told)
        .init();

    // Two threads carry everything that waits. The window has the main one for itself.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .context("cannot start the threads")?;
    let next = {
        let _inside = runtime.enter();
        run(&runtime)
    };
    // The program for calls ends with this. Nothing else may take long.
    runtime.shutdown_timeout(LAST_WORK);
    if let Some(next) = next? {
        next.run().context("the app does not come back")?;
    }
    Ok(())
}

/// Runs until somebody quits, and says what to start then.
fn run(runtime: &Runtime) -> anyhow::Result<Option<Restart>> {
    let folder = std::env::var_os(FOLDER);
    let identity = folder
        .as_deref()
        .map_or_else(Identity::real, |folder| Identity::beside(Path::new(folder)));
    #[cfg(feature = "stage")]
    if let Some(script) = stage::script() {
        let parts = Parts::open(folder.as_deref(), identity)?;
        return parts.play(&script).map(|()| None);
    }

    let Some(start) = runtime.block_on(start(&identity)) else {
        ensure!(
            !std::env::args().any(|it| it == window::ONCE),
            "the app runs already, so this start shows nothing"
        );
        // The one that runs already shows its window now.
        return Ok(None);
    };
    let files = files::open(folder.as_deref()).context("there is no place to keep anything")?;
    recovery::keep_notes(files.folder());
    let journal = Journal::new(files.clone());
    let asked = recovery::restart::trouble(&start.arguments);
    let way = match asked {
        Some(trouble) => journal.begin_recovery(trouble),
        None => journal.begin(),
    };
    match way {
        Way::Usual => {
            let is_real = identity.is_real;
            let parts = Parts::open(folder.as_deref(), identity)?;
            if is_real {
                adoption::adopt(&parts.computer.files, &parts.computer.keychain);
            }
            window::open(
                parts.computer,
                Programs::new(true, parts.shelf),
                parts.resources,
                start,
                &journal,
            )
        }
        Way::Recover(trouble) if asked.is_none() => {
            // It gets a program of its own, which knows from its start what not to use.
            Ok(Some(Restart::recovery(trouble)))
        }
        Way::Recover(trouble) => Ok(help(&files, &journal, trouble, start.instance)),
        Way::GiveUp => {
            recovery::give_up(&files);
            Ok(None)
        }
    }
}

/// Opens the window that helps. If that fails too, the system says something in its place.
fn help(
    files: &Files,
    journal: &Journal,
    trouble: Trouble,
    instance: Option<Instance>,
) -> Option<Restart> {
    let window = catch_unwind(AssertUnwindSafe(|| {
        let (http, outside) = clients()?;
        let resources = Resources::new(http, outside);
        recovery::open(files, journal, trouble, resources, instance)
    }));
    match window {
        Ok(Ok(next)) => next,
        error => {
            tracing::error!(?error, "there is no help");
            recovery::give_up(files);
            journal.leave_recovery();
            None
        }
    }
}

/// What asks the server, and what asks anybody else.
fn clients() -> anyhow::Result<(Client, Client)> {
    let http = veyvox_client::link::http_client().context("cannot connect to anything")?;
    let outside = veyvox_client::link::outside_client().context("cannot connect to anything")?;
    Ok((http, outside))
}

/// Everything that the window needs.
struct Parts {
    computer: Computer,
    shelf: Shelf,
    resources: Resources,
}

impl Parts {
    fn open(folder: Option<&OsStr>, identity: Identity) -> anyhow::Result<Self> {
        let is_played = is_played();
        let files = files::open(folder).context("there is no place to keep anything")?;
        let (http, outside) = clients()?;
        let resources = Resources::new(http.clone(), outside.clone());
        let keychain = Keychain::new(folder);
        #[cfg(feature = "stage")]
        let keychain = keychain.with(stage::token());
        let detector = || detector::detector(files.folder().to_owned(), outside.clone());
        // Nothing of this computer is in the pictures of a script.
        #[cfg(feature = "stage")]
        let detector = if is_played {
            stage::detector()?
        } else {
            detector()
        };
        #[cfg(not(feature = "stage"))]
        let detector = detector();
        #[cfg(feature = "stage")]
        let updater = if is_played {
            Updater::pretended(stage::update()?, stage::waits_for_update())
        } else {
            Updater::new(files.folder())
        };
        #[cfg(not(feature = "stage"))]
        let updater = Updater::new(files.folder());
        let clipboard = Clipboard::open(!is_played)?;
        blitz_shell::set_text_clipboard(Box::new(clipboard.clone()));
        let computer = Computer {
            attachments: Attachments::open(files.folder(), programs::lighter())
                .context("no file can be sent")?,
            clipboard,
            detector,
            dialogs: Dialogs {
                #[cfg(feature = "stage")]
                choices: is_played.then(stage::choices),
                window: Arc::default(),
            },
            sounds: Sounds::open(files.folder()).context("no sound can be kept")?,
            files,
            grip: Grip::default(),
            http,
            identity,
            keychain,
            outside,
            resources: resources.clone(),
            system: System::new(),
            tastes: Arc::default(),
            theme: Arc::default(),
            updater,
        };
        Ok(Self {
            computer,
            resources,
            shelf: Shelf::new(folder),
        })
    }

    #[cfg(feature = "stage")]
    fn play(self, script: &[String]) -> anyhow::Result<()> {
        stage::play(
            self.computer,
            &Programs::new(false, self.shelf),
            self.resources,
            script,
        )
    }
}

/// Whether a script plays the app.
#[cfg(feature = "stage")]
fn is_played() -> bool {
    stage::script().is_some()
}

#[cfg(not(feature = "stage"))]
const fn is_played() -> bool {
    false
}

/// Becomes the one app that runs, or `None` if there is one already. That one learns what
/// this was started with.
async fn start(identity: &Identity) -> Option<Start> {
    let arguments: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    let claim = if recovery::restart::follows(&arguments) {
        Instance::take_over(identity, &arguments, LAST_WORK * 2).await
    } else {
        Instance::claim(identity, &arguments).await
    };
    let instance = match claim {
        Ok(Claim::First(instance)) => Some(instance),
        Ok(Claim::Other) => return None,
        Err(error) => {
            tracing::warn!(%error, "another start will open another window");
            None
        }
    };
    registration::introduce(identity);
    Some(Start {
        instance,
        arguments,
    })
}
