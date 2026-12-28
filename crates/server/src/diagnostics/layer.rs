//! What the server logs, and where it breaks, without a word of what it was about.

use std::{
    panic,
    sync::{Arc, OnceLock},
};

use tracing::Subscriber;
use tracing_subscriber::{Layer, layer::Context};

use super::{Diagnostics, Event, Level, Source};

/// Events with this target are about reports, which are in the log already.
pub const REPORTS: &str = "veyvox::reports";
/// Where the server's own events come from.
const OWN: &str = "veyvox";

/// Takes down what is logged, once it knows where: logging starts before anything
/// else, also before the settings are read.
#[derive(Clone, Default)]
pub struct Recorder(Arc<OnceLock<Diagnostics>>);

impl Recorder {
    /// Records everything from now on in there.
    pub fn record_in(&self, diagnostics: Diagnostics) {
        // There is only one server, so there is no second log.
        let _ = self.0.set(diagnostics);
    }

    fn record(&self, event: &Event) {
        if let Some(diagnostics) = self.0.get() {
            diagnostics.record(Source::Server, event);
        }
    }
}

impl<S: Subscriber> Layer<S> for Recorder {
    fn on_event(&self, event: &tracing::Event<'_>, _context: Context<'_, S>) {
        let metadata = event.metadata();
        let level = match *metadata.level() {
            tracing::Level::ERROR => Level::Error,
            tracing::Level::WARN => Level::Warning,
            tracing::Level::INFO if metadata.target().starts_with(OWN) => Level::Info,
            _ => return,
        };

        if metadata.target() != REPORTS {
            self.record(&Event::logged(level, metadata.file(), metadata.line()));
        }
    }
}

/// Also records where the program panics. What it says goes where it went before.
pub fn record_panics(recorder: Recorder) {
    let before = panic::take_hook();
    panic::set_hook(Box::new(move |panic| {
        let place = panic.location();
        recorder.record(&Event::logged(
            Level::Error,
            place.map(panic::Location::file),
            place.map(panic::Location::line),
        ));
        before(panic);
    }));
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;
    use tracing_subscriber::layer::SubscriberExt as _;

    use super::*;
    use crate::diagnostics::Room;

    #[test]
    fn the_place_of_an_event_is_recorded_and_its_text_is_not() {
        let directory = TempDir::new().unwrap();
        let diagnostics = Diagnostics::start(directory.path().to_owned(), Room::default());
        let recorder = Recorder::default();
        let subscriber = tracing_subscriber::registry().with(recorder.clone());

        tracing::subscriber::with_default(subscriber, || {
            tracing::error!("before there is a log");
            recorder.record_in(diagnostics.clone());
            tracing::warn!(name = "alice", "a secret");
            tracing::info!(target: "somebody_else", "nothing special");
            tracing::debug!("nothing at all");
            tracing::warn!(target: REPORTS, "known already");
        });
        diagnostics.flush();

        let path = directory.path().join("diagnostics-000000000000000.jsonl");
        let text = std::fs::read_to_string(path).unwrap();
        assert_eq!(text.lines().count(), 1, "{text}");
        assert!(text.contains(r#""level":"warning""#), "{text}");
        assert!(text.contains("layer.rs:"), "{text}");
        assert!(
            !text.contains("alice") && !text.contains("secret"),
            "{text}"
        );
    }
}
