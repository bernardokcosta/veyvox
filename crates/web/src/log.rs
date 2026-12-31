//! What goes wrong, in the console of the browser.

use std::fmt::{Debug, Write as _};

use tracing::{
    Event, Level, Metadata, Subscriber,
    field::{Field, Visit},
    span,
};
use veyvox_client::reports::{crash_place, logged};
use web_sys::console;

use crate::browser::storage;

/// Writes warnings and errors.
struct Console;

/// Says from now on what goes wrong.
pub(crate) fn begin() {
    // There is only one, so this cannot fail.
    let _ = tracing::subscriber::set_global_default(Console);
    std::panic::set_hook(Box::new(|panic| {
        if let Some(it) = panic.location() {
            storage::keep_crash(&crash_place(it.file(), it.line(), it.column()));
        }
        console::error_1(&panic.to_string().into());
    }));
}

#[derive(Default)]
struct Words(String);

impl Visit for Words {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        // Writing to a text cannot fail.
        let _ = if field.name() == "message" {
            write!(self.0, " {value:?}")
        } else {
            write!(self.0, " {}={value:?}", field.name())
        };
    }
}

impl Subscriber for Console {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        *metadata.level() <= Level::WARN
    }

    fn event(&self, event: &Event<'_>) {
        let metadata = event.metadata();
        let mut words = Words(metadata.target().to_owned());
        event.record(&mut words);
        let words = words.0.into();
        if *metadata.level() == Level::ERROR {
            console::error_1(&words);
            if let (Some(file), Some(line)) = (metadata.file(), metadata.line()) {
                logged(file, line);
            }
        } else {
            console::warn_1(&words);
        }
    }

    fn new_span(&self, _: &span::Attributes<'_>) -> span::Id {
        span::Id::from_u64(1)
    }

    fn record(&self, _: &span::Id, _: &span::Record<'_>) {}
    fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}
    fn enter(&self, _: &span::Id) {}
    fn exit(&self, _: &span::Id) {}
}
