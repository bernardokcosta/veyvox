//! Messages that are not with the server yet survive the end of the app.

use std::{collections::BTreeSet, time::Duration};

use dioxus::prelude::*;
use veyvox_client::time::sleep;
use veyvox_client::world::outbox::{Unsent, UploadId};

use crate::{account::use_view, desk::use_desk, own::use_own, transfers::Transfers};

const NAME: &str = "outbox";
/// Most messages are with the server before this, and never written down.
const SAVE_AFTER: Duration = Duration::from_millis(300);

/// What was not sent the last time.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Left(Vec<Unsent>);

impl Left {
    pub(crate) fn files(&self) -> BTreeSet<UploadId> {
        self.0.iter().flat_map(Unsent::uploads).collect()
    }
}

pub(crate) fn use_left() -> Left {
    let own = use_own();
    use_hook(|| Left(own.load(NAME).unwrap_or_default()))
}

/// Goes on with what was left, and writes down what is not sent.
pub(crate) fn use_kept_outbox(left: Left, transfers: &Transfers) {
    let own = use_own();
    let desk = use_desk();
    let transfers = *transfers;
    let mut has_begun = use_signal(|| false);
    use_effect(move || {
        if *has_begun.peek() {
            return;
        }
        let left = left.0.clone();
        desk.change(|world| {
            let mut needs = world.send_unsent(left);
            // It can have ended right before the message was told.
            for (upload, item) in transfers.there() {
                needs.extend(world.uploaded(upload, item));
            }
            needs
        });
        has_begun.set(true);
    });

    let unsent = use_view(veyvox_client::world::World::unsent).unwrap_or_default();
    let unsent = use_memo(use_reactive!(|unsent| unsent));
    use_resource(move || {
        // Until then what is on the disk is all there is.
        let unsent = has_begun().then(&*unsent);
        let own = own.clone();
        async move {
            if let Some(unsent) = unsent {
                sleep(SAVE_AFTER).await;
                own.save(NAME, &unsent);
            }
        }
    });
}
