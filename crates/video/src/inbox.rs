//! What waits for an encoder that works on a thread of its own.
//!
//! At most one picture waits. A newer one takes its place: a picture that is late is worth
//! less than the next one, and nothing piles up behind an encoder that is too slow.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use parking_lot::{Condvar, Mutex};

use crate::{
    CodecError, EncoderSetup, Picture, Stamp,
    steady::{Allowance, Next},
};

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
    /// Give it a picture, after it was told how many bits per second there are, if that is not
    /// what it was.
    Give(Waiting, Option<u32>),
    /// Tell that this picture is not encoded: there is no room for it.
    LeaveOut(Stamp),
    /// End.
    Stop,
}

struct State {
    waiting: Option<Waiting>,
    allowance: Allowance,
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
pub(crate) struct Inbox {
    state: Mutex<State>,
    changed: Condvar,
}

impl Inbox {
    /// For an encoder that was made for this.
    pub(crate) fn new(setup: &EncoderSetup) -> Self {
        Self {
            state: Mutex::new(State {
                waiting: None,
                allowance: Allowance::new(setup.bitrate, setup.rate),
                wanted: 0,
                made: 0,
                busy: None,
                has: 0,
                is_stopping: false,
                failure: None,
            }),
            changed: Condvar::new(),
        }
    }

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

    /// There are so many bits per second from now on.
    pub(crate) fn set_rate(&self, bitrate: u32) {
        // Without any there are no pictures either, and encoders do not know such a number.
        if bitrate > 0 {
            self.state.lock().allowance.set(bitrate);
        }
    }

    /// The encoder is done with the oldest picture it has, and made so many bytes of it. None if
    /// it left it out.
    pub(crate) fn spent(&self, bytes: usize) {
        self.state.lock().allowance.spent(bytes);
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
            if state.wanted > 0
                && state.has < most
                && let Some(picture) = state.waiting.take()
            {
                let at = picture.stamp.render_ms;
                let Next::Encode(bitrate) = state.allowance.before(at, picture.is_key) else {
                    // Some encoders give a picture only when they get another. One that got none
                    // has not stopped.
                    state.busy = state.busy.map(|_| Instant::now());
                    return Task::LeaveOut(picture.stamp);
                };
                state.wanted -= 1;
                state.has += 1;
                state.busy.get_or_insert_with(Instant::now);
                return Task::Give(picture, bitrate);
            }
            self.changed.wait(&mut state);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MemoryPicture, Profile, Size};

    fn inbox() -> Inbox {
        Inbox::new(&EncoderSetup {
            size: Size::new(2, 2),
            rate: 60,
            bitrate: 600,
            is_screen: true,
            profile: Profile::High,
        })
    }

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
        let inbox = inbox();
        assert!(inbox.offer(picture(1, true)).unwrap().is_none());
        assert_eq!(inbox.offer(picture(2, false)).unwrap().unwrap().rtp, 1);
        inbox.want();

        let Task::Give(given, None) = inbox.wait(1) else {
            panic!("there is a picture");
        };
        assert_eq!(given.stamp.rtp, 2);
        assert!(given.is_key, "somebody still needs a key frame");
    }

    #[test]
    fn what_is_ready_comes_before_what_waits() {
        let inbox = inbox();
        inbox.offer(picture(1, false)).unwrap();
        inbox.want();
        inbox.set_rate(1200);
        inbox.made();

        assert!(matches!(inbox.wait(1), Task::Take));
        assert!(matches!(inbox.wait(1), Task::Give(_, Some(1200))));
        inbox.stop();
        assert!(matches!(inbox.wait(1), Task::Stop));
    }

    #[test]
    fn an_encoder_with_enough_gets_no_more() {
        let inbox = inbox();
        inbox.want();
        inbox.want();
        inbox.offer(picture(1, false)).unwrap();
        assert!(matches!(inbox.wait(1), Task::Give(..)));
        inbox.offer(picture(2, false)).unwrap();
        inbox.made();

        assert!(matches!(inbox.wait(1), Task::Take));
        assert!(matches!(inbox.wait(1), Task::Give(..)));
    }

    #[test]
    fn a_picture_for_which_there_is_no_room_is_left_out() {
        let inbox = inbox();
        inbox.want();
        inbox.offer(picture(1, true)).unwrap();
        assert!(matches!(inbox.wait(1), Task::Give(..)));
        inbox.spent(1000);
        inbox.made();
        inbox.want();
        assert!(matches!(inbox.wait(1), Task::Take));

        inbox.offer(picture(2, false)).unwrap();
        assert!(matches!(
            inbox.wait(1),
            Task::LeaveOut(Stamp { rtp: 2, .. })
        ));
        // The encoder is still waiting for one.
        inbox.offer(picture(3, true)).unwrap();
        assert!(matches!(inbox.wait(1), Task::Give(..)));
    }

    #[test]
    fn an_encoder_that_gets_no_picture_has_not_stopped() {
        let inbox = inbox();
        inbox.want();
        inbox.want();
        inbox.offer(picture(1, true)).unwrap();
        assert!(matches!(inbox.wait(2), Task::Give(..)));
        inbox.spent(1000);
        inbox.offer(picture(2, false)).unwrap();
        let long_ago = Instant::now().checked_sub(PATIENCE * 2).unwrap();
        inbox.state.lock().busy = Some(long_ago);

        assert!(matches!(inbox.wait(2), Task::LeaveOut(_)));
        assert!(inbox.offer(picture(3, false)).is_ok());

        inbox.state.lock().busy = Some(long_ago);
        assert!(inbox.offer(picture(4, false)).is_err());
    }

    #[test]
    fn one_that_failed_takes_nothing() {
        let inbox = inbox();
        inbox.fail("the card is gone".into());

        assert!(matches!(
            inbox.offer(picture(1, false)),
            Err(CodecError::Failed(_))
        ));
        assert!(matches!(inbox.wait(1), Task::Stop));
    }
}
