//! What happens when the app itself fails: it starts again, and if that does not help, a
//! small window offers what may.
//!
//! [`journal`] remembers how the last starts went, [`note`] writes down where the app
//! failed, [`watchdog`] notices a window that does not answer, [`restart`] starts the
//! program once more, and [`window`] is what helps. That window is a process of its own that
//! uses as little as possible of what may be broken. See `docs/systems/clients.md`.

mod journal;
mod note;
pub(crate) mod restart;
mod watchdog;
mod window;

use std::{
    process, thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use tokio::{task::spawn_blocking, time::sleep};
use veyvox_native::files::Files;
use veyvox_ui::Trouble;

use self::watchdog::{BEAT, Pulse, watch};
pub(crate) use self::{
    journal::{Journal, Way},
    note::keep_notes,
    restart::Restart,
    window::{give_up, open},
};

/// Whoever is there for so long has started.
const SETTLED: Duration = Duration::from_secs(5);
/// How long the end of a program may take that does not answer.
const LAST_WORDS: Duration = Duration::from_secs(3);

fn now_ms() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| {
        u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
    })
}

/// Goes on in the page of a window, and with that on its thread: what it does is a sign that
/// the window works.
#[derive(Clone)]
pub(crate) struct Life {
    journal: Journal,
    pulse: Pulse,
}

impl Life {
    pub(crate) fn new(journal: Journal) -> Self {
        Self {
            journal,
            pulse: Pulse::default(),
        }
    }

    /// Never ends.
    pub(crate) async fn go_on(self) {
        sleep(SETTLED).await;
        let journal = self.journal.clone();
        // It waits for the disk, which the window never does.
        spawn_blocking(move || journal.settle());
        loop {
            self.pulse.answer();
            sleep(BEAT).await;
        }
    }

    /// Ends the app if its window does not answer any more, and offers help.
    ///
    /// Only on Windows: on macOS a dialog keeps that thread busy for as long as it is open,
    /// and with Wayland a window that nobody sees may wait for its next picture. And not
    /// while somebody works on the app: a debugger stops everything.
    pub(crate) fn guard(&self, files: Files) {
        if !cfg!(windows) || cfg!(debug_assertions) {
            return;
        }
        let watched = watch(self.pulse.clone(), BEAT, move || {
            tracing::error!("the window does not answer any more");
            files.finish();
            leave_for(Restart::recovery(Trouble::Stuck));
        });
        if let Err(error) = watched {
            tracing::warn!(%error, "nobody will notice if the window stops");
        }
    }
}

/// The app failed while its window was there: it starts again, or offers help if it just did
/// that. Does not come back, because nothing in here can be trusted to end well.
pub(crate) fn fail(journal: &Journal, is_hidden: bool) -> ! {
    leave_for(if journal.fail(now_ms()) {
        Restart::usual(is_hidden)
    } else {
        Restart::recovery(Trouble::Crashed)
    })
}

/// Ends this program at once, for another. The program for calls ends when it notices.
fn leave_for(restart: Restart) -> ! {
    if let Err(error) = restart.run() {
        tracing::error!(%error, "the app does not come back");
    }
    // Whatever hangs could also hang the usual end.
    let last_words = thread::Builder::new().spawn(|| {
        thread::sleep(LAST_WORDS);
        process::abort();
    });
    drop(last_words);
    process::exit(1)
}
