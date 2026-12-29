use std::rc::Rc;

use dioxus::prelude::*;
use veyvox_client::files::Outbound;

use crate::host::{Host, use_host};

/// Files from outside that somebody holds over a place that takes them.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Held {
    /// Over how many elements they are: each one is entered and left by itself.
    depth: Signal<u32>,
    host: CopyValue<Rc<dyn Host>>,
}

pub(crate) fn use_held() -> Held {
    let depth = use_signal(|| 0);
    let host = use_host();
    let host = use_hook(|| CopyValue::new(host));
    Held { depth, host }
}

impl Held {
    pub(crate) fn is_over(self) -> bool {
        *self.depth.read() > 0
    }

    // What it is that somebody holds is only told when they let go of it.
    pub(crate) fn enter(mut self, event: &DragEvent) {
        event.prevent_default();
        self.depth += 1;
    }

    #[expect(clippy::unused_self, reason = "it is one of four that belong together")]
    pub(crate) fn over(self, event: &DragEvent) {
        // Otherwise it cannot be dropped here.
        event.prevent_default();
        event.data_transfer().set_drop_effect("copy");
    }

    pub(crate) fn leave(mut self) {
        let depth = *self.depth.peek();
        self.depth.set(depth.saturating_sub(1));
    }

    /// What was let go of.
    pub(crate) fn drop(mut self, event: &DragEvent) -> Vec<Outbound> {
        self.depth.set(0);
        let files = self.host.peek().dropped_files(event);
        if !files.is_empty() {
            event.prevent_default();
        }
        files
    }
}
