//! The match as one player sees it: they themselves are ahead of the server, so that what
//! they do is seen at once, and the others are a little behind it, so that they never jump.

use std::collections::VecDeque;

use crate::{
    body::{Body, Buttons, HZ, Look},
    space::Point,
    wire::{Input, Picture, REPEATED, write_inputs},
    world::{Player, SEATS},
};

/// Steps that are kept, to compare them with what the server says: two seconds.
const KEPT: usize = 128;
/// Steps calculated at once, after the page stood still. The rest is left out.
const MOST_AT_ONCE: u32 = 32;
/// A picture comes with every second step.
pub const EVERY: u32 = 2;
/// How far behind the newest picture others are shown, in steps: two pictures, so losing one
/// is not seen.
const BEHIND: f64 = 2.0 * EVERY as f64;
/// How far others go on without news, in steps.
const MOST_GUESSED: f64 = 6.0;
/// The part of what the clock has to change that changes in a second. Nobody sees it.
const ADJUSTS: f64 = 0.05;
/// How long it takes until half of a correction was shown, in seconds.
const SMOOTH: f64 = 0.05;
/// A correction as large as this is no mistake, but a new start.
const TOO_FAR: f32 = 2.0;
/// A step that the server had no input for costs this many steps of time. It is given back
/// with [`FORGIVES`] steps a second.
const PENALTY: f64 = 0.5;
const FORGIVES: f64 = 0.02;
const MOST_EXTRA: f64 = 8.0;

/// What the connection says, all of it in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Line {
    /// The time of the room, as the server has it now.
    pub time: f64,
    /// To the server and back.
    pub round_trip: f64,
    /// How much that varies.
    pub jitter: f64,
}

/// Somebody else, as they are shown.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shown {
    /// Where their feet are.
    pub place: Point,
    /// Everything else, as the last picture has it.
    pub player: Player,
}

/// One player.
#[derive(Debug)]
pub struct Client {
    seat: usize,
    /// How somebody was after a step, and what they did in it, by step.
    bodies: [Body; KEPT],
    inputs: [Input; KEPT],
    /// The last step that was calculated. `None` before the first picture.
    newest: Option<u32>,
    /// Which step it is now for the player, with the part of it that is over.
    now: f64,
    /// How far ahead of the time of the room that is, in steps.
    lead: f64,
    /// More than the line says is needed.
    extra: f64,
    /// Which step others are shown at.
    others_at: f64,
    pictures: VecDeque<Picture>,
    /// From where the player is to where they are shown.
    off: Point,
    time: f64,
    corrections: u32,
}

impl Client {
    /// Somebody with this seat.
    #[must_use]
    pub fn new(seat: usize) -> Self {
        Self {
            seat,
            bodies: [Body::default(); KEPT],
            inputs: [Input::default(); KEPT],
            newest: None,
            now: 0.0,
            lead: 0.0,
            extra: 0.0,
            others_at: 0.0,
            pictures: VecDeque::new(),
            off: Point::default(),
            time: 0.0,
            corrections: 0,
        }
    }

    /// Hears what the server says. Pictures may come twice, late, or never.
    pub fn take(&mut self, picture: Picture) {
        let last = self.pictures.back();
        if last.is_some_and(|last| last.step >= picture.step) {
            return;
        }
        let missed = last.map_or(0, |last| picture.missed.wrapping_sub(last.missed));
        self.extra = (self.extra + f64::from(missed) * PENALTY).min(MOST_EXTRA);
        if let Some(own) = picture.players.get(self.seat).copied().flatten() {
            self.compare(picture.step, own.body);
        }
        self.pictures.push_back(picture);
        if self.pictures.len() > KEPT / EVERY as usize {
            self.pictures.pop_front();
        }
    }

    /// Starts from what the server says if this calculated something else, and does everything
    /// again that came after it.
    fn compare(&mut self, step: u32, body: Body) {
        let Some(newest) = self.newest else {
            self.begin(step, body);
            return;
        };
        if newest < step || newest - step >= KEPT as u32 {
            // The page stood still, and knows nothing of the time since.
            self.begin(step, body);
            return;
        }
        if self.bodies[slot(step)] == body {
            return;
        }
        let before = self.bodies[slot(newest)];
        self.bodies[slot(step)] = body;
        for step in step + 1..=newest {
            self.calculate(step);
        }
        let after = self.bodies[slot(newest)];
        self.corrections += 1;
        let off = self.off + (before.place() - after.place());
        let is_new_start = before.is_out != after.is_out || off.length() > TOO_FAR;
        self.off = if is_new_start { Point::default() } else { off };
    }

    fn begin(&mut self, step: u32, body: Body) {
        self.bodies[slot(step)] = body;
        self.newest = Some(step);
        self.off = Point::default();
    }

    fn calculate(&mut self, step: u32) {
        let Input { buttons, look, .. } = self.inputs[slot(step)];
        self.bodies[slot(step)] = self.bodies[slot(step - 1)].step(buttons, look);
    }

    /// Goes on to now, with what the player does. Gives what to send, if there is something.
    pub fn advance(&mut self, line: Line, buttons: Buttons, look: Look) -> Option<Vec<u8>> {
        self.follow(line);
        let newest = self.newest?;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "less than nothing is nothing, and a room is over long before the other end"
        )]
        let wanted = self.now as u32;
        if wanted <= newest {
            return None;
        }
        let first = (newest + 1).max(wanted.saturating_sub(MOST_AT_ONCE - 1));
        if first > newest + 1 {
            self.bodies[slot(first - 1)] = self.bodies[slot(newest)];
        }
        for step in first..=wanted {
            let behind = (f64::from(step) - self.others_at).max(0.0) as f32 * Input::PARTS;
            self.inputs[slot(step)] = Input {
                buttons,
                look,
                // Too much becomes the most there is.
                behind: behind.round() as u16,
            };
            self.calculate(step);
        }
        self.newest = Some(wanted);

        let count = REPEATED.min(wanted as usize) as u32;
        let inputs: [Input; REPEATED] = std::array::from_fn(|at| {
            let before = REPEATED as u32 - 1 - at as u32;
            self.inputs[slot(wanted.saturating_sub(before))]
        });
        Some(write_inputs(wanted, &inputs[REPEATED - count as usize..]))
    }

    /// Decides which step it is now for the player, and which one others are shown at.
    fn follow(&mut self, line: Line) {
        let steps = |milliseconds: f64| milliseconds * f64::from(HZ) / 1000.0;
        let passed = ((line.time - self.time) / 1000.0).max(0.0);
        self.time = line.time;
        self.extra = (self.extra - passed * FORGIVES).max(0.0);

        // An input has to be there before its step, and a little more, for what varies.
        let lead = steps(line.round_trip / 2.0 + 2.0 * line.jitter) + 1.0 + self.extra;
        // A picture is there after half the way.
        let behind = BEHIND + steps(line.round_trip / 2.0 + 2.0 * line.jitter);
        let room = steps(line.time);
        let change = f64::from(HZ) * ADJUSTS * passed;
        let is_far = self.newest.is_none() || (lead - self.lead).abs() > f64::from(HZ) / 4.0;
        if is_far {
            self.lead = lead;
            self.others_at = room - behind;
        } else {
            self.lead += (lead - self.lead).clamp(-change, change);
            let others_at = self.others_at + steps(passed * 1000.0);
            self.others_at = others_at + (room - behind - others_at).clamp(-change, change);
        }
        self.now = room + self.lead;
        self.off = self.off * (0.5_f64.powf(passed / SMOOTH) as f32);
    }

    /// Where the feet of the player are now. The step that is not over yet is there already, so
    /// a key is seen with the next picture.
    #[must_use]
    pub fn place(&self, buttons: Buttons, look: Look) -> Point {
        let Some(newest) = self.newest else {
            return Point::default();
        };
        let body = self.bodies[slot(newest)];
        let part = (self.now - f64::from(newest)).clamp(0.0, 1.0) as f32;
        let next = body.step(buttons, look);
        body.place().toward(next.place(), part) + self.off
    }

    /// What the last picture says about the player.
    #[must_use]
    pub fn own(&self) -> Option<Player> {
        self.pictures.back()?.players.get(self.seat).copied()?
    }

    /// The others, by seat.
    #[must_use]
    pub fn others(&self) -> [Option<Shown>; SEATS] {
        let later = self
            .pictures
            .iter()
            .position(|picture| f64::from(picture.step) >= self.others_at);
        std::array::from_fn(|seat| {
            if seat == self.seat {
                return None;
            }
            let Some(later) = later else {
                return self.guess(seat);
            };
            let after = &self.pictures[later];
            let player = after.players[seat]?;
            let before = &self.pictures[later.saturating_sub(1)];
            let place = match before.players[seat] {
                Some(before_it) if before_it.body.is_out == player.body.is_out => {
                    let way = f64::from((after.step - before.step).max(1));
                    let part = (self.others_at - f64::from(before.step)) / way;
                    let part = part.clamp(0.0, 1.0) as f32;
                    before_it.body.place().toward(player.body.place(), part)
                }
                _ => player.body.place(),
            };
            Some(Shown { place, player })
        })
    }

    /// Somebody of whom there is no news: they go on as they did, for a moment.
    fn guess(&self, seat: usize) -> Option<Shown> {
        let last = self.pictures.back()?;
        let player = last.players[seat]?;
        let steps = (self.others_at - f64::from(last.step)).min(MOST_GUESSED);
        let Point([x, _, z]) = player.body.speed();
        let way = Point([x, 0.0, z]) * (steps as f32 / HZ as f32);
        Some(Shown {
            place: player.body.place() + way,
            player,
        })
    }

    /// How often the server said something else than this had calculated.
    #[must_use]
    pub const fn corrections(&self) -> u32 {
        self.corrections
    }

    /// How far ahead of the server the player is, in steps.
    #[must_use]
    pub const fn lead(&self) -> f64 {
        self.lead
    }
}

const fn slot(step: u32) -> usize {
    step as usize % KEPT
}
