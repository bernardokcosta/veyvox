//! How somebody moves. The server and the page of the player calculate exactly this.
//!
//! What is left after a step is rounded to what a message carries. So both have the same bits,
//! and a page that calculated ahead sees at once whether it was right.

use crate::space::{BLOCKS, Block, Point};

/// Steps in a second. The manifest says the same.
pub const HZ: u32 = 64;
#[expect(clippy::cast_precision_loss, reason = "it is small")]
const STEP: f32 = 1.0 / HZ as f32;
/// Parts of a meter that a place is rounded to. The arena fits into 16 bits with it.
const FINE: f32 = 1024.0;
/// The same for meters a second.
const FINE_SPEED: f32 = 512.0;

const RUN: f32 = 7.0;
const GRIP: f32 = 70.0;
const GRIP_IN_AIR: f32 = 14.0;
const JUMP: f32 = 5.4;
const FALL: f32 = 15.0;
const HALF_WIDTH: f32 = 0.35;
const HEIGHT: f32 = 1.8;
/// Where the eyes are, and where a shot begins.
pub const EYES: f32 = 1.6;

/// What somebody holds down, a bit each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Buttons(pub u8);

impl Buttons {
    /// Runs to where they look.
    pub const FORWARD: u8 = 1;
    /// Runs the other way.
    pub const BACK: u8 = 1 << 1;
    /// Runs to the left.
    pub const LEFT: u8 = 1 << 2;
    /// Runs to the right.
    pub const RIGHT: u8 = 1 << 3;
    /// Jumps from the ground.
    pub const JUMP: u8 = 1 << 4;
    /// Shoots as often as possible.
    pub const FIRE: u8 = 1 << 5;

    /// Whether this one is down.
    #[must_use]
    pub const fn has(self, button: u8) -> bool {
        self.0 & button != 0
    }

    const fn way(self, more: u8, less: u8) -> f32 {
        match (self.has(more), self.has(less)) {
            (true, false) => 1.0,
            (false, true) => -1.0,
            _ => 0.0,
        }
    }
}

/// Where somebody looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Look {
    /// Around, in parts of 65536. 0 looks away from the viewer.
    pub yaw: u16,
    /// Up, in parts of 65536 of a whole turn.
    pub pitch: i16,
}

impl Look {
    const TURN: f32 = std::f32::consts::TAU / 65_536.0;

    /// What is nearest to these angles, in radians.
    #[must_use]
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "one turn more or less is the same"
    )]
    pub fn of(yaw: f32, pitch: f32) -> Self {
        let most = std::f32::consts::FRAC_PI_2;
        Self {
            yaw: ((yaw / Self::TURN).round() as i64) as u16,
            pitch: (pitch.clamp(-most, most) / Self::TURN).round() as i16,
        }
    }

    /// The direction, one meter long.
    #[must_use]
    pub fn direction(self) -> Point {
        let (yaw, pitch) = (
            f32::from(self.yaw) * Self::TURN,
            f32::from(self.pitch) * Self::TURN,
        );
        Point([
            -yaw.sin() * pitch.cos(),
            pitch.sin(),
            -yaw.cos() * pitch.cos(),
        ])
    }
}

/// Somebody in the arena, as a message has them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Body {
    /// Where the feet are.
    at: [i16; 3],
    speed: [i16; 3],
    is_standing: bool,
    /// Hit too often, and waits for the next start.
    pub is_out: bool,
}

impl Body {
    /// How many bytes it has in a message.
    pub const LENGTH: usize = 13;

    /// Somebody who begins here.
    #[must_use]
    pub fn at(place: Point) -> Self {
        Self {
            at: rounded(place, FINE),
            is_standing: true,
            ..Self::default()
        }
    }

    /// Where the feet are, in meters.
    #[must_use]
    pub fn place(&self) -> Point {
        exact(self.at, FINE)
    }

    /// In meters a second.
    #[must_use]
    pub fn speed(&self) -> Point {
        exact(self.speed, FINE_SPEED)
    }

    /// The same person one step later.
    #[must_use]
    pub fn step(mut self, buttons: Buttons, look: Look) -> Self {
        if self.is_out {
            return self;
        }
        let mut speed = self.run(buttons, look);
        if self.is_standing && buttons.has(Buttons::JUMP) {
            speed.0[1] = JUMP;
        }
        speed.0[1] -= FALL * STEP;

        let (place, speed, is_standing) = slide(self.place(), speed);
        self.at = rounded(place, FINE);
        self.speed = rounded(speed, FINE_SPEED);
        self.is_standing = is_standing;
        self
    }

    /// The speed they want, as far as the ground or the air lets them.
    fn run(&self, buttons: Buttons, look: Look) -> Point {
        let forward = Look { pitch: 0, ..look }.direction();
        let right = Point([-forward.0[2], 0.0, forward.0[0]]);
        let way = forward * buttons.way(Buttons::FORWARD, Buttons::BACK)
            + right * buttons.way(Buttons::RIGHT, Buttons::LEFT);
        // Across is not faster than straight on.
        let wanted = way * (RUN / way.length().max(1.0));

        let speed = self.speed();
        let mut change = wanted - speed;
        change.0[1] = 0.0;
        let most = if self.is_standing { GRIP } else { GRIP_IN_AIR } * STEP;
        speed + change * (most / change.length().max(most))
    }

    /// Writes it into a message.
    pub fn write(&self, to: &mut Vec<u8>) {
        for side in self.at.iter().chain(&self.speed) {
            to.extend(side.to_le_bytes());
        }
        to.push(u8::from(self.is_standing) | u8::from(self.is_out) << 1);
    }

    /// Reads what [`Body::write`] wrote.
    #[must_use]
    pub fn read(from: &[u8; Self::LENGTH]) -> Self {
        let side = |at: usize| i16::from_le_bytes([from[2 * at], from[2 * at + 1]]);
        Self {
            at: [side(0), side(1), side(2)],
            speed: [side(3), side(4), side(5)],
            is_standing: from[12] & 1 != 0,
            is_out: from[12] & 2 != 0,
        }
    }
}

/// What a person whose feet are here fills.
#[must_use]
pub fn shape(feet: Point) -> Block {
    let [x, y, z] = feet.0;
    Block {
        low: [x - HALF_WIDTH, y, z - HALF_WIDTH],
        high: [x + HALF_WIDTH, y + HEIGHT, z + HALF_WIDTH],
    }
}

/// Goes one step, one direction after the other, and stops at what is in the way. Says
/// whether that was the ground.
fn slide(mut place: Point, mut speed: Point) -> (Point, Point, bool) {
    /// Rounding must not put anybody into a wall, so they stop before it, and a step that
    /// would end closer than half of that stops as well.
    const GAP: f32 = 2.0 / FINE;
    let mut is_standing = false;
    for axis in [1, 0, 2] {
        let by = speed.0[axis] * STEP;
        place.0[axis] += by;
        for block in &BLOCKS {
            let own = shape(place);
            if !own.grown(GAP / 2.0).meets(block) {
                continue;
            }
            place.0[axis] += if by > 0.0 {
                block.low[axis] - own.high[axis] - GAP
            } else {
                block.high[axis] - own.low[axis] + GAP
            };
            is_standing |= axis == 1 && by <= 0.0;
            speed.0[axis] = 0.0;
        }
    }
    (place, speed, is_standing)
}

#[expect(clippy::cast_possible_truncation, reason = "the arena is that small")]
fn rounded(point: Point, fine: f32) -> [i16; 3] {
    point.0.map(|side| (side * fine).round() as i16)
}

fn exact(point: [i16; 3], fine: f32) -> Point {
    Point(point.map(|side| f32::from(side) / fine))
}

#[cfg(test)]
mod tests {
    use super::*;

    const AHEAD: Look = Look { yaw: 0, pitch: 0 };

    fn after(mut body: Body, steps: u32, buttons: u8) -> Body {
        for _ in 0..steps {
            body = body.step(Buttons(buttons), AHEAD);
        }
        body
    }

    #[test]
    fn somebody_runs_where_they_look_and_stops_soon() {
        let start = Body::at(Point([6.0, 0.0, 20.0]));

        let running = after(start, HZ, Buttons::FORWARD);

        let way = start.place() - running.place();
        assert!((6.0..7.0).contains(&way.0[2]), "{way:?}");
        assert!(way.0[0].abs() < 0.01, "{way:?}");
        assert_eq!(after(running, 16, 0).speed(), Point::default());
    }

    #[test]
    fn nobody_gets_through_a_wall_or_the_ground() {
        for (number, start) in crate::space::STARTS.into_iter().enumerate() {
            let mut body = Body::at(Point(start));
            for step in 0..3000_u16 {
                let look = Look {
                    yaw: step.wrapping_mul(97).wrapping_add(8000 * number as u16),
                    pitch: 0,
                };
                body = body.step(Buttons(Buttons::FORWARD | Buttons::JUMP), look);

                let own = shape(body.place());
                let inside = BLOCKS.iter().find(|block| own.meets(block));
                assert_eq!(inside, None, "{body:?}");
            }
        }
    }

    #[test]
    fn a_jump_reaches_what_is_as_high_as_a_table() {
        let mut body = Body::at(Point([6.0, 0.0, 20.0]));
        let mut highest = 0.0_f32;
        for step in 0..HZ {
            let jump = if step == 0 { Buttons::JUMP } else { 0 };
            body = body.step(Buttons(jump), AHEAD);
            highest = highest.max(body.place().0[1]);
        }

        assert!((0.8..1.1).contains(&highest), "{highest}");
        assert!(body.is_standing);
    }

    #[test]
    fn a_message_has_all_of_somebody() {
        let body = after(
            Body::at(Point([6.0, 0.0, 20.0])),
            9,
            Buttons::FORWARD | Buttons::JUMP,
        );
        let mut message = Vec::new();

        body.write(&mut message);

        assert_eq!(Body::read(&message.try_into().unwrap()), body);
    }

    #[test]
    fn whoever_is_out_goes_nowhere() {
        let body = Body {
            is_out: true,
            ..Body::at(Point([6.0, 0.0, 20.0]))
        };

        assert_eq!(after(body, 10, Buttons::FORWARD), body);
    }
}
