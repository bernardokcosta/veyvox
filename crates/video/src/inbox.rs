//! What waits for an encoder that works on a thread of its own.
//!
//! At most one picture waits. A newer one takes its place: a picture that is late is worth
//! less than the next one, and nothing piles up behind an encoder that is too slow.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use parking_lot::{Condvar, Mutex};

use crate::{CodecError, Picture, Stamp};

/// An encoder that has had pictures for this long and gives nothing has stopped.
const PATIENCE: Duration = Duration::from_secs(2);

/// A picture that waits.
pub(crate) struct Waiting {
    pub(crate) picture: Arc<dyn Picture>,
    pub(crate) stamp: Stamp,
    pub(crate) is_key: bool,
}

/// What the thread should do next.
pub(crate) enum Task {
    /// Take what the encoder made.
    Take,
    /// Give it a picture.
    Give(Waiting),
    /// Tell it how many bits per second there are.
    Rate(u32),
    /// End.
    Stop,
}

#[derive(Default)]
struct State {
    waiting: Option<Waiting>,
    rate: Option<u32>,
    /// How many pictures the encoder asked for.
    wanted: u32,
    /// How many it has made.
    made: u32,
    /// Since when it has had pictures and given nothing.
    busy: Option<Instant>,
    /// How many it has.
    has: u32,
    is_stopping: bool,
    failure: Option<String>,
}

/// Between whoever has pictures, the encoder that asks for them and the thread that serves it.
#[derive(Default)]
pub(crate) struct Inbox {
    state: Mutex<State>,
    changed: Condvar,
}

impl Inbox {
    fn change(&self, change: impl FnOnce(&mut State)) {
        change(&mut self.state.lock());
        self.changed.notify_one();
    }

    /// Puts a picture there. Gives back what the picture it takes the place of came with.
    ///
    /// # Errors
    ///
    /// If the encoder does not work any more.
    pub(crate) fn offer(&self, mut next: Waiting) -> Result<Option<Stamp>, CodecError> {
        let mut state = self.state.lock();
        if let Some(failure) = &state.failure {
            return Err(CodecError::Failed(failure.clone()));
        }
        if state.busy.is_some_and(|since| since.elapsed() > PATIENCE) {
            return Err(CodecError::Failed("it gives nothing any more".into()));
        }

        let late = state.waiting.take();
        next.is_key |= late.as_ref().is_some_and(|late| late.is_key);
        state.waiting = Some(next);
        drop(state);
        self.changed.notify_one();
        Ok(late.map(|late| late.stamp))
    }

    pub(crate) fn set_rate(&self, bitrate: u32) {
        self.change(|state| state.rate = Some(bitrate));
    }

    /// The encoder has room for one more.
    pub(crate) fn want(&self) {
        self.change(|state| state.wanted += 1);
    }

    /// The encoder has made something.
    pub(crate) fn made(&self) {
        self.change(|state| state.made += 1);
    }

    pub(crate) fn fail(&self, failure: String) {
        self.change(|state| state.failure = Some(failure));
    }

    pub(crate) fn stop(&self) {
        self.change(|state| state.is_stopping = true);
    }

    /// Waits for what to do. A picture is only given when the encoder asked for one and has
    /// fewer than so many.
    pub(crate) fn wait(&self, most: u32) -> Task {
        let mut state = self.state.lock();
        loop {
            if state.is_stopping || state.failure.is_some() {
                return Task::Stop;
            }
            if state.made > 0 {
                state.made -= 1;
                state.has = state.has.saturating_sub(1);
                state.busy = (state.has > 0).then(Instant::now);
                return Task::Take;
            }
            if let Some(rate) = state.rate.take() {
                return Task::Rate(rate);
            }
            if state.wanted > 0
                && state.has < most
                && let Some(picture) = state.waiting.take()
            {
                state.wanted -= 1;
                state.has += 1;
                state.busy.get_or_insert_with(Instant::now);
                return Task::Give(picture);
            }
            self.changed.wait(&mut state);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MemoryPicture, Size};

    fn picture(rtp: u32, is_key: bool) -> Waiting {
        Waiting {
            picture: Arc::new(MemoryPicture::new(Size::new(2, 2))),
            stamp: Stamp {
                rtp,
                ..Stamp::default()
            },
            is_key,
        }
    }

    #[test]
    fn a_newer_picture_takes_the_place_of_one_that_waits() {
        let inbox = Inbox::default();
        assert!(inbox.offer(picture(1, true)).unwrap().is_none());
        assert_eq!(inbox.offer(picture(2, false)).unwrap().unwrap().rtp, 1);
        inbox.want();

        let Task::Give(given) = inbox.wait(1) else {
            panic!("there is a picture");
        };
        assert_eq!(given.stamp.rtp, 2);
        assert!(given.is_key, "somebody still needs a key frame");
    }

    #[test]
    fn what_is_ready_comes_before_what_waits() {
        let inbox = Inbox::default();
        inbox.offer(picture(1, false)).unwrap();
        inbox.want();
        inbox.set_rate(5);
        inbox.made();

        assert!(matches!(inbox.wait(1), Task::Take));
        assert!(matches!(inbox.wait(1), Task::Rate(5)));
        assert!(matches!(inbox.wait(1), Task::Give(_)));
        inbox.stop();
        assert!(matches!(inbox.wait(1), Task::Stop));
    }

    #[test]
    fn an_encoder_with_enough_gets_no_more() {
        let inbox = Inbox::default();
        inbox.want();
        inbox.want();
        inbox.offer(picture(1, false)).unwrap();
        assert!(matches!(inbox.wait(1), Task::Give(_)));
        inbox.offer(picture(2, false)).unwrap();
        inbox.made();

        assert!(matches!(inbox.wait(1), Task::Take));
        assert!(matches!(inbox.wait(1), Task::Give(_)));
    }

    #[test]
    fn one_that_failed_takes_nothing() {
        let inbox = Inbox::default();
        inbox.fail("the card is gone".into());

        assert!(matches!(
            inbox.offer(picture(1, false)),
            Err(CodecError::Failed(_))
        ));
        assert!(matches!(inbox.wait(1), Task::Stop));
    }
}
