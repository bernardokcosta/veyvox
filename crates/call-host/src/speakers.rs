//! The speakers that play what there is to hear.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use veyvox_audio::{Problem, Purpose, Speakers};

use crate::{
    keeper::{Bell, Device},
    room::Room,
};

/// How long to wait before speakers are tried again.
const RETRY: Duration = Duration::from_secs(2);

/// Speakers that are open.
pub(crate) struct Open {
    wanted: Option<String>,
    /// The wanted ones are not there, and these are others.
    is_other: bool,
    is_gone: Arc<AtomicBool>,
    _speakers: Speakers,
}

/// Opens the speakers that are needed, and others if those are not there.
pub(crate) struct Mouthpiece {
    room: Arc<Room>,
    bell: Bell<u32>,
    open: Option<Open>,
    /// The devices of the last time.
    seen: u32,
}

impl Mouthpiece {
    pub(crate) const fn new(room: Arc<Room>, bell: Bell<u32>) -> Self {
        Self {
            room,
            bell,
            open: None,
            seen: 0,
        }
    }

    fn try_open(&self, device: Option<&str>) -> Result<(Speakers, Arc<AtomicBool>), Problem> {
        let is_gone = Arc::new(AtomicBool::new(false));
        let (room, bell) = (Arc::clone(&self.room), self.bell.clone());
        let (gone, ended_bell) = (Arc::clone(&is_gone), self.bell.clone());
        let speakers = Speakers::open(
            device,
            Purpose::Call,
            move |piece, played| {
                if room.fill(piece, played.latency) {
                    bell.ring();
                }
            },
            move |problem| {
                tracing::info!(%problem, "the speakers are gone");
                gone.store(true, Ordering::Relaxed);
                ended_bell.ring();
            },
        )?;
        Ok((speakers, is_gone))
    }

    fn open(&self, wanted: Option<String>) -> Result<Open, Problem> {
        let (opened, is_other) = match self.try_open(wanted.as_deref()) {
            Err(problem) if wanted.is_some() => {
                tracing::info!(%problem, "other speakers are used");
                (self.try_open(None)?, true)
            }
            opened => (opened?, false),
        };
        let (speakers, is_gone) = opened;
        Ok(Open {
            wanted,
            is_other,
            is_gone,
            _speakers: speakers,
        })
    }
}

impl Device for Mouthpiece {
    /// Counts how often the devices of the computer changed.
    type Wanted = u32;

    fn follow(&mut self, changes: &u32) -> Option<Duration> {
        let has_changed = std::mem::replace(&mut self.seen, *changes) != *changes;
        let Some(needed) = self.room.needs(Instant::now()) else {
            self.open = None;
            return None;
        };

        let fits = |open: &Open| {
            open.wanted == needed.device
                && !open.is_gone.load(Ordering::Relaxed)
                // Those that are wanted could be back.
                && !(open.is_other && has_changed)
        };
        if self.open.as_ref().is_some_and(fits) {
            return needed.lingers;
        }
        // Two at once would both ask everybody for sound.
        self.open = None;
        if needed.lingers.is_some() {
            return None;
        }
        match self.open(needed.device) {
            Ok(open) => {
                self.open = Some(open);
                None
            }
            Err(problem) => {
                tracing::warn!(%problem, "there are no speakers");
                self.room.cannot_play();
                Some(RETRY)
            }
        }
    }
}
