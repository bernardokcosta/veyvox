//! Makes one steady sound of streams that come and go.

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use veyvox_voice::Limiter;

use crate::{PIECE_TIME, StereoPiece};

/// A stream that gave nothing for this long is silent, not late.
const SILENT_AFTER: Duration = Duration::from_millis(60);
/// How much of a stream waits for others that are slower, in samples: 200 ms.
const MOST_WAITING: usize = 20 * PIECE_SAMPLES;
/// How much silence makes up for a pause of the whole computer, at most.
const MOST_MISSED: Duration = Duration::from_millis(200);

const PIECE_SAMPLES: usize = 2 * crate::PIECE;

/// Adds the streams of what a computer plays.
///
/// A program that plays nothing gives nothing, not silence. Whoever is sent the sum needs a
/// piece every 10 ms all the same.
#[derive(Debug)]
pub(crate) struct Together<Id> {
    streams: Vec<Stream<Id>>,
    limiter: Limiter,
    /// When the last piece was due.
    last: Instant,
}

#[derive(Debug)]
struct Stream<Id> {
    id: Id,
    waiting: VecDeque<f32>,
    heard: Instant,
}

impl<Id: PartialEq> Together<Id> {
    pub(crate) const fn new(now: Instant) -> Self {
        Self {
            streams: Vec::new(),
            limiter: Limiter::new(),
            last: now,
        }
    }

    pub(crate) fn add(&mut self, id: Id, now: Instant) {
        self.streams.push(Stream {
            id,
            waiting: VecDeque::with_capacity(MOST_WAITING + PIECE_SAMPLES),
            heard: now,
        });
    }

    #[cfg(any(test, target_os = "linux"))]
    pub(crate) fn remove(&mut self, id: &Id) {
        self.streams.retain(|stream| stream.id != *id);
    }

    /// Takes what a stream played: 48 kHz, left and right in turn.
    pub(crate) fn push(&mut self, id: &Id, samples: impl IntoIterator<Item = f32>, now: Instant) {
        let Some(stream) = self.streams.iter_mut().find(|stream| stream.id == *id) else {
            return;
        };

        stream.waiting.extend(samples);
        stream.heard = now;
        // Whole frames, or left and right would change places.
        let too_much = stream.waiting.len().saturating_sub(MOST_WAITING);
        stream.waiting.drain(..too_much.next_multiple_of(2));
    }

    /// Gives the next piece, if it is time for one.
    pub(crate) fn next(&mut self, now: Instant) -> Option<StereoPiece> {
        let flows = |stream: &Stream<Id>| now.duration_since(stream.heard) < SILENT_AFTER;
        let is_full = |stream: &Stream<Id>| stream.waiting.len() >= PIECE_SAMPLES;
        let flowing = self.streams.iter().filter(|stream| flows(stream)).count();
        let full = self.streams.iter().filter(|stream| is_full(stream)).count();
        if flowing > 0 {
            let all_are_full = self.streams.iter().all(|s| is_full(s) || !flows(s));
            // Two devices are never equally fast: the slower one waits for nobody.
            let one_waits_long = self
                .streams
                .iter()
                .any(|stream| stream.waiting.len() > MOST_WAITING / 2);
            if full == 0 || !(all_are_full || one_waits_long) {
                return None;
            }
            self.last = now;
            return Some(self.sum());
        }

        if now.duration_since(self.last) < PIECE_TIME {
            return None;
        }
        self.last = (self.last + PIECE_TIME).max(now.checked_sub(MOST_MISSED).unwrap_or(now));
        Some(self.sum())
    }

    fn sum(&mut self) -> StereoPiece {
        let mut piece = [0.0; PIECE_SAMPLES];
        let mut heard = 0;
        for stream in &mut self.streams {
            let count = stream.waiting.len().min(PIECE_SAMPLES);
            if count > 0 {
                heard += 1;
            }
            for (sum, sample) in piece.iter_mut().zip(stream.waiting.drain(..count)) {
                *sum += sample;
            }
        }

        // One alone was already limited by who made it.
        if heard > 1 || !self.limiter.is_resting() {
            for frame in piece.as_chunks_mut::<2>().0 {
                let gain = self.limiter.next(frame[0].abs().max(frame[1].abs()));
                *frame = frame.map(|sample| sample * gain);
            }
        }
        piece
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: Duration = PIECE_TIME;
    const NONE: [f32; 0] = [];

    /// All pieces there are at this moment, by their first sample.
    fn pieces(together: &mut Together<u8>, now: Instant) -> Vec<f32> {
        std::iter::from_fn(|| together.next(now))
            .map(|piece| piece[0])
            .collect()
    }

    #[test]
    fn silence_comes_as_fast_as_time_goes_by() {
        let start = Instant::now();
        let mut together = Together::<u8>::new(start);

        assert_eq!(pieces(&mut together, start), NONE);
        assert_eq!(pieces(&mut together, start + STEP), [0.0]);
        assert_eq!(pieces(&mut together, start + 4 * STEP), [0.0; 3]);
        assert_eq!(pieces(&mut together, start + 4 * STEP), NONE);
    }

    #[test]
    fn a_computer_that_slept_does_not_send_hours_of_silence() {
        let start = Instant::now();
        let mut together = Together::<u8>::new(start);

        let after = pieces(&mut together, start + Duration::from_hours(1));
        assert!(after.len() <= 21, "{}", after.len());
    }

    #[test]
    fn what_is_played_comes_at_once_and_only_once() {
        let start = Instant::now();
        let mut together = Together::new(start);
        together.add(1, start);
        together.push(&1, [0.5; 2 * PIECE_SAMPLES + 100], start);

        assert_eq!(pieces(&mut together, start), [0.5; 2]);
        assert_eq!(pieces(&mut together, start + 2 * STEP), NONE);
    }

    #[test]
    fn when_it_ends_its_rest_and_silence_follow() {
        let start = Instant::now();
        let mut together = Together::new(start);
        together.add(1, start);
        together.push(&1, [0.5; 100], start);

        assert_eq!(pieces(&mut together, start + 5 * STEP), NONE);
        assert_eq!(
            pieces(&mut together, start + 6 * STEP),
            [0.5, 0.0, 0.0, 0.0, 0.0, 0.0]
        );
    }

    #[test]
    fn streams_that_play_together_are_added_and_wait_for_each_other() {
        let start = Instant::now();
        let mut together = Together::new(start);
        together.add(1, start);
        together.add(2, start);
        together.push(&1, [0.5; PIECE_SAMPLES], start);
        assert_eq!(pieces(&mut together, start), NONE);

        together.push(&2, [0.25; PIECE_SAMPLES], start + STEP);
        assert_eq!(pieces(&mut together, start + STEP), [0.75]);
    }

    #[test]
    fn nobody_waits_for_a_stream_that_is_paused_or_gone() {
        let start = Instant::now();
        let mut together = Together::new(start);
        for id in [1, 2, 3] {
            together.add(id, start);
        }
        let later = start + SILENT_AFTER;
        together.push(&1, [0.5; PIECE_SAMPLES], later);
        together.push(&3, [0.5; 100], later);
        assert_eq!(pieces(&mut together, later), NONE);

        together.remove(&3);
        assert_eq!(pieces(&mut together, later), [0.5]);
    }

    #[test]
    fn a_stream_that_is_faster_does_not_pile_up() {
        let start = Instant::now();
        let mut together = Together::new(start);
        together.add(1, start);
        together.add(2, start);
        for _ in 0..100 {
            together.push(&1, [0.5; PIECE_SAMPLES], start);
            together.push(&2, [0.25; 10], start);
        }

        assert_ne!(pieces(&mut together, start), NONE);
        assert!(together.streams[0].waiting.len() <= MOST_WAITING / 2);
    }

    #[test]
    fn two_loud_streams_stay_below_full_scale() {
        let start = Instant::now();
        let mut together = Together::new(start);
        for id in [1, 2] {
            together.add(id, start);
            together.push(&id, [0.9; PIECE_SAMPLES], start);
        }

        assert!(together.next(start).unwrap().iter().all(|s| *s <= 1.0));
    }
}
