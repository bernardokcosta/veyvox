//! One at a time for each upload.

use std::{collections::HashMap, sync::Arc, time::Duration};

use parking_lot::Mutex;
use tokio::{
    sync::{Mutex as Queue, OwnedMutexGuard, watch},
    time::timeout,
};
use veyvox_protocol::ErrorCode;

use super::UploadId;
use crate::Result;

/// How long to wait for whoever has the turn. They end soon after they learn that
/// somebody waits, unless the file is whole and being looked at.
const PATIENCE: Duration = Duration::from_secs(20);

/// Who works on which upload.
#[derive(Default)]
pub(super) struct Turns(Mutex<HashMap<UploadId, Arc<Slot>>>);

struct Slot {
    queue: Arc<Queue<()>>,
    /// How many wait.
    waiting: watch::Sender<usize>,
}

impl Default for Slot {
    fn default() -> Self {
        Self {
            queue: Arc::default(),
            waiting: watch::Sender::new(0),
        }
    }
}

/// Nobody else touches the upload as long as this is there.
pub(super) struct Turn {
    waiting: watch::Receiver<usize>,
    _slot: Arc<Slot>,
    _guard: OwnedMutexGuard<()>,
}

impl Turn {
    /// Waits until somebody else wants to go on with the upload. A client that lost
    /// its connection comes back long before the server notices that it did.
    pub(super) async fn wanted_by_others(&mut self) {
        if self.waiting.wait_for(|waiting| *waiting > 0).await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

/// Counts somebody as waiting for as long as they do.
struct Waiting<'a>(&'a watch::Sender<usize>);

impl<'a> Waiting<'a> {
    fn new(waiting: &'a watch::Sender<usize>) -> Self {
        waiting.send_modify(|waiting| *waiting += 1);
        Self(waiting)
    }
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.0.send_modify(|waiting| *waiting -= 1);
    }
}

impl Turns {
    /// Waits for the turn, and tells whoever has it.
    ///
    /// # Errors
    ///
    /// Refuses with `upload_conflict` if it takes too long.
    pub(super) async fn take(&self, id: &UploadId) -> Result<Turn> {
        let slot = self.slot(id);
        let guard = {
            let _waiting = Waiting::new(&slot.waiting);
            timeout(PATIENCE, Arc::clone(&slot.queue).lock_owned())
                .await
                .map_err(|_| ErrorCode::UploadConflict)?
        };
        Ok(Turn::new(slot, guard))
    }

    /// The turn, if nobody has it.
    pub(super) fn try_take(&self, id: &UploadId) -> Option<Turn> {
        let slot = self.slot(id);
        let guard = Arc::clone(&slot.queue).try_lock_owned().ok()?;
        Some(Turn::new(slot, guard))
    }

    fn slot(&self, id: &UploadId) -> Arc<Slot> {
        let mut slots = self.0.lock();
        slots.retain(|_, slot| Arc::strong_count(slot) > 1);
        Arc::clone(slots.entry(id.clone()).or_default())
    }
}

impl Turn {
    fn new(slot: Arc<Slot>, guard: OwnedMutexGuard<()>) -> Self {
        Self {
            waiting: slot.waiting.subscribe(),
            _slot: slot,
            _guard: guard,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn whoever_has_the_turn_learns_that_somebody_waits() {
        let turns = Arc::new(Turns::default());
        let id = UploadId::random();
        let mut first = turns.take(&id).await.unwrap();
        assert!(turns.try_take(&id).is_none());

        let second = {
            let (turns, id) = (Arc::clone(&turns), id.clone());
            tokio::spawn(async move { turns.take(&id).await.map(drop) })
        };
        first.wanted_by_others().await;
        drop(first);

        second.await.unwrap().unwrap();
        assert!(turns.try_take(&id).is_some());
        turns.slot(&UploadId::random());
        assert_eq!(turns.0.lock().len(), 1);
    }
}
