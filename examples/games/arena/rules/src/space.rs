//! Places, and what stands in the way.

use std::ops::{Add, AddAssign, Mul, Sub};

/// A place or a way, in meters: to the right, up, and back.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point(pub [f32; 3]);

impl Point {
    /// How long it is.
    #[must_use]
    pub fn length(self) -> f32 {
        self.0.iter().map(|side| side * side).sum::<f32>().sqrt()
    }

    /// The place that is this part of the way to another one.
    #[must_use]
    pub fn toward(self, other: Self, part: f32) -> Self {
        self + (other - self) * part
    }
}

impl Add for Point {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self(std::array::from_fn(|axis| self.0[axis] + other.0[axis]))
    }
}

impl Sub for Point {
    type Output = Self;

    fn sub(self, other: Self) -> Self {
        Self(std::array::from_fn(|axis| self.0[axis] - other.0[axis]))
    }
}

impl Mul<f32> for Point {
    type Output = Self;

    fn mul(self, by: f32) -> Self {
        Self(self.0.map(|side| side * by))
    }
}

impl AddAssign for Point {
    fn add_assign(&mut self, other: Self) {
        *self = *self + other;
    }
}

/// Something with straight sides. The page reads its six numbers as they are.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Block {
    /// Its lowest corner.
    pub low: [f32; 3],
    /// Its highest corner.
    pub high: [f32; 3],
}

impl Block {
    /// This one, larger on every side.
    #[must_use]
    pub fn grown(self, by: f32) -> Self {
        Self {
            low: self.low.map(|side| side - by),
            high: self.high.map(|side| side + by),
        }
    }

    /// Whether the two are in each other.
    #[must_use]
    pub fn meets(&self, other: &Self) -> bool {
        (0..3).all(|axis| self.low[axis] < other.high[axis] && other.low[axis] < self.high[axis])
    }

    /// How far something flies from here in this direction until it hits this.
    #[must_use]
    pub fn hit_from(&self, from: Point, direction: Point) -> Option<f32> {
        let (mut enters, mut leaves) = (0.0_f32, f32::INFINITY);
        for axis in 0..3 {
            let (at, step) = (from.0[axis], direction.0[axis]);
            if step.abs() < f32::EPSILON {
                if at < self.low[axis] || at > self.high[axis] {
                    return None;
                }
                continue;
            }
            let (one, other) = ((self.low[axis] - at) / step, (self.high[axis] - at) / step);
            enters = enters.max(one.min(other));
            leaves = leaves.min(one.max(other));
        }
        (enters <= leaves).then_some(enters)
    }
}

const fn block(low: [f32; 3], high: [f32; 3]) -> Block {
    Block { low, high }
}

/// The arena: the ground, four walls, and what to hide behind.
pub static BLOCKS: [Block; 14] = [
    block([-25.0, -1.0, -25.0], [25.0, 0.0, 25.0]),
    block([-25.0, 0.0, -25.0], [25.0, 4.0, -24.0]),
    block([-25.0, 0.0, 24.0], [25.0, 4.0, 25.0]),
    block([-25.0, 0.0, -25.0], [-24.0, 4.0, 25.0]),
    block([24.0, 0.0, -25.0], [25.0, 4.0, 25.0]),
    block([-3.0, 0.0, -3.0], [3.0, 2.5, 3.0]),
    block([-3.0, 0.0, 3.0], [3.0, 1.2, 5.0]),
    block([-14.0, 0.0, -12.0], [-8.0, 2.2, -11.0]),
    block([8.0, 0.0, 11.0], [14.0, 2.2, 12.0]),
    block([-12.0, 0.0, 8.0], [-11.0, 2.2, 14.0]),
    block([11.0, 0.0, -14.0], [12.0, 2.2, -8.0]),
    block([-18.0, 0.0, -1.0], [-16.0, 1.0, 1.0]),
    block([16.0, 0.0, -1.0], [18.0, 1.0, 1.0]),
    block([-1.0, 0.0, 15.0], [1.0, 1.0, 17.0]),
];

/// Where people begin. They look to the middle.
pub const STARTS: [[f32; 3]; 8] = [
    [-20.0, 0.0, -20.0],
    [20.0, 0.0, 20.0],
    [20.0, 0.0, -20.0],
    [-20.0, 0.0, 20.0],
    [0.0, 0.0, -20.0],
    [0.0, 0.0, 20.0],
    [-20.0, 0.0, 5.0],
    [20.0, 0.0, -5.0],
];
