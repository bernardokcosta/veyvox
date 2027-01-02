//! What goes wrong in the app, for the reports to the server. See
//! `docs/systems/diagnostics.md`.

use std::{
    fs,
    panic::{self, Location, PanicHookInfo},
    path::Path,
};

use tracing::{Event, Level, Subscriber};
use tracing_subscriber::{Layer, layer::Context};
use veyvox_client::reports::{CRASHED_AT, crash_place, logged};

/// Beside the log: hears where an error was written into it, and not what it says.
#[derive(Debug)]
pub struct Told;

impl<S: Subscriber> Layer<S> for Told {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        let metadata = event.metadata();
        if *metadata.level() != Level::ERROR {
            return;
        }
        if let (Some(file), Some(line)) = (metadata.file(), metadata.line()) {
            logged(file, line);
        }
    }
}

/// Keeps in the folder of the app where it failed, to be told at the next start.
pub fn keep_crash(folder: &Path, failure: &PanicHookInfo<'_>) {
    if let Some(it) = failure.location() {
        keep_place(folder, it);
    }
}

/// Keeps that it failed without a panic, at this place.
pub fn keep_place(folder: &Path, at: &Location<'_>) {
    let place = crash_place(at.file(), at.line(), at.column());
    // Directly, because whoever else writes may be what failed. Best effort: it is only for
    // whoever runs the server.
    let _ = fs::write(
        folder.join(format!("{CRASHED_AT}.json")),
        format!("\"{place}\""),
    );
}

/// Does so for every failure from now on.
pub fn keep_crashes(folder: &Path) {
    let folder = folder.to_owned();
    let usual = panic::take_hook();
    panic::set_hook(Box::new(move |failure| {
        keep_crash(&folder, failure);
        usual(failure);
    }));
}

#[cfg(test)]
mod tests {
    use tracing_subscriber::layer::SubscriberExt as _;
    use veyvox_client::reports::{Trouble, next_logged};

    use super::*;

    #[tokio::test]
    async fn only_errors_are_told() {
        let log = tracing_subscriber::registry().with(Told);
        tracing::subscriber::with_default(log, || {
            tracing::warn!("this is no error");
            tracing::error!("about somebody");
        });

        let Trouble::Logged(place) = next_logged().await else {
            panic!("it is about something else");
        };

        let line = line!() - 7;
        assert_eq!(place, format!("troubles.rs:{line}"));
    }
}
