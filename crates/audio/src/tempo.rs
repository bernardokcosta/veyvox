//! Plays faster or slower, and as high or low as before.

use crate::RATE;

type Frame = [f32; 2];

const MS: usize = RATE as usize / 1000;
/// How long the pieces are that are put one after the other.
const PIECE: usize = 40 * MS;
/// How long one goes over into the next.
const OVERLAP: usize = 8 * MS;
/// How far a piece may be moved so that it fits to the one before.
const REACH: usize = 15 * MS;
/// What a piece adds to what was played.
const STEP: usize = PIECE - OVERLAP;

/// Changes how fast sound is played. It cuts the sound into short pieces and leaves some
/// out, or plays some twice. Each one is taken from where it fits best to the one before, so
/// that waves are not cut in the middle.
#[derive(Debug, Clone)]
pub struct Tempo {
    /// How many frames go in for one that comes out.
    speed: f64,
    waiting: Vec<Frame>,
    /// Where in what waits the next piece begins. It can be after the end of that.
    next: f64,
    /// How the last piece would have gone on.
    tail: Vec<Frame>,
}

impl Tempo {
    /// Plays `percent` as fast.
    #[must_use]
    pub fn new(percent: u16) -> Self {
        Self {
            speed: f64::from(percent.max(1)) / 100.0,
            waiting: Vec::new(),
            next: 0.0,
            tail: Vec::new(),
        }
    }

    /// Takes frames, and adds what they become.
    pub fn push(&mut self, frames: &[Frame], played: &mut Vec<Frame>) {
        #[expect(clippy::float_cmp, reason = "it is only this if it was made from 100")]
        let is_usual = self.speed == 1.0;
        if is_usual {
            played.extend_from_slice(frames);
            return;
        }

        self.waiting.extend_from_slice(frames);
        loop {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "it is a place in a list"
            )]
            let start = self.next as usize;
            let Some(room) = self.waiting.get(start..start + REACH + PIECE) else {
                break;
            };
            let piece = &room[best_place(&self.tail, room)..][..PIECE];
            if self.tail.is_empty() {
                played.extend_from_slice(&piece[..OVERLAP]);
            } else {
                played.extend(go_over(&self.tail, piece));
            }
            played.extend_from_slice(&piece[OVERLAP..STEP]);
            self.tail.clear();
            self.tail.extend_from_slice(&piece[STEP..]);
            #[expect(clippy::cast_precision_loss, reason = "it is small")]
            let step = STEP as f64;
            self.next += step * self.speed;
        }

        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss,
            reason = "it is a place in a list"
        )]
        {
            let done = (self.next as usize).min(self.waiting.len());
            self.waiting.drain(..done);
            self.next -= done as f64;
        }
    }
}

/// From one piece to another.
fn go_over(from: &[Frame], to: &[Frame]) -> impl Iterator<Item = Frame> {
    #[expect(clippy::cast_precision_loss, reason = "it is small")]
    let length = OVERLAP as f32;
    from.iter()
        .zip(to)
        .enumerate()
        .map(move |(at, (from, to))| {
            #[expect(clippy::cast_precision_loss, reason = "it is small")]
            let share = at as f32 / length;
            [0, 1].map(|side| from[side] * (1.0 - share) + to[side] * share)
        })
}

/// Where in a room something begins that sounds most like `tail`.
fn best_place(tail: &[Frame], room: &[Frame]) -> usize {
    if tail.is_empty() {
        return 0;
    }
    let one = |frame: &Frame| frame[0] + frame[1];
    let tail: Vec<f32> = tail.iter().map(one).collect();
    let room: Vec<f32> = room[..REACH + OVERLAP].iter().map(one).collect();
    let mut energy: f32 = room[..OVERLAP].iter().map(|it| it * it).sum();
    let mut best = (f32::MIN, 0);
    for place in 0..=REACH {
        let part = &room[place..place + OVERLAP];
        let likeness: f32 = tail.iter().zip(part).map(|(a, b)| a * b).sum();
        let score = likeness / energy.max(1e-9).sqrt();
        if score > best.0 {
            best = (score, place);
        }
        if let Some(next) = room.get(place + OVERLAP) {
            energy += next * next - room[place] * room[place];
        }
    }
    best.1
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const TONE: f32 = 220.0;

    #[expect(clippy::cast_precision_loss, reason = "it is short")]
    fn tone(length: usize) -> Vec<Frame> {
        let sample = |at: usize| (at as f32 / RATE as f32 * TONE * std::f32::consts::TAU).sin();
        (0..length).map(|at| [sample(at) * 0.5; 2]).collect()
    }

    fn played(percent: u16, frames: &[Frame]) -> Vec<Frame> {
        let mut tempo = Tempo::new(percent);
        let mut played = Vec::new();
        for frames in frames.chunks(700) {
            tempo.push(frames, &mut played);
        }
        played
    }

    /// How often a wave goes up through the middle in a second.
    #[expect(clippy::cast_precision_loss, reason = "both are small")]
    fn pitch(frames: &[Frame]) -> f32 {
        let ups = frames
            .windows(2)
            .filter(|it| it[0][0] < 0.0 && it[1][0] >= 0.0);
        ups.count() as f32 * RATE as f32 / frames.len() as f32
    }

    #[test]
    fn the_usual_speed_changes_nothing() {
        let frames = tone(5_000);
        assert_eq!(played(100, &frames), frames);
    }

    #[rstest]
    fn a_tone_takes_another_time_and_stays_as_high(
        #[values(25, 50, 75, 125, 150, 200)] percent: u16,
    ) {
        let seconds = 4;
        let played = played(percent, &tone(seconds * RATE as usize));

        let expected = seconds * RATE as usize * 100 / usize::from(percent);
        // The last pieces wait for more.
        assert!(played.len() <= expected + PIECE, "{}", played.len());
        assert!(played.len() + 4 * PIECE * 100 / usize::from(percent) > expected);
        assert!((pitch(&played) - TONE).abs() < 3.0, "{}", pitch(&played));
        // Nothing clicks: no step is larger than those of the wave itself.
        let largest = played
            .windows(2)
            .map(|it| (it[1][0] - it[0][0]).abs())
            .fold(0.0, f32::max);
        assert!(largest < 0.03, "{largest}");
    }

    #[test]
    fn silence_stays_silent() {
        let played = played(150, &vec![[0.0; 2]; 20_000]);
        assert!(!played.is_empty() && played.iter().flatten().all(|it| it.abs() < f32::EPSILON));
    }
}
