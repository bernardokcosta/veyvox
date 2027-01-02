//! The match, as the server has it. Nobody else decides anything.

use std::collections::VecDeque;

use crate::{
    body::{Body, Buttons, EYES, HZ, Look, shape},
    space::{BLOCKS, Point, STARTS},
    wire::{Input, Picture},
};

/// So many people can play.
pub const SEATS: usize = 16;
/// How many steps of the past are kept, to judge shots: half a second.
const PAST: usize = 32;
/// How many steps ahead an input may come.
const AHEAD: usize = 64;
/// Steps between two shots.
const RELOAD: u8 = 8;
const DAMAGE: u8 = 25;
/// What everybody begins with.
pub const HEALTH: u8 = 100;
/// Steps until somebody who was hit too often is back.
const PAUSE: u32 = 2 * HZ;
/// Whoever hits so many others wins.
pub const GOAL: u8 = 15;
/// What somebody may see later than the way of a message explains, in steps: the pictures
/// between which the page shows the others, and a network that is not steady.
const LENIENCE: f32 = 14.0;

/// What everybody knows of a player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Player {
    /// Where and how fast.
    pub body: Body,
    /// Where they look.
    pub look: Look,
    /// From [`HEALTH`] down to nothing.
    pub health: u8,
    /// How often they shot. It starts over at 256, so a lost message loses no sound.
    pub shots: u8,
    /// How many others they hit too often.
    pub score: u8,
}

/// What only the server knows of a player.
#[derive(Debug, Clone)]
struct Seat {
    player: Player,
    /// For the steps to come, by step.
    inputs: [Option<(u32, Input)>; AHEAD],
    last: Input,
    missed: u8,
    reload: u8,
    back_at: u32,
    /// How long a message takes to them and back, in steps.
    way: f32,
}

/// Something that everybody has to hear, whatever gets lost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// Somebody hit somebody.
    Hit {
        /// The seat of who did.
        by: u8,
        /// The seat of who was hit.
        whom: u8,
        /// Whether they are out now.
        is_out: bool,
    },
    /// Somebody won, and everything starts over.
    Won {
        /// Their seat.
        by: u8,
    },
}

/// The match.
#[derive(Debug, Default)]
pub struct World {
    step: u32,
    seats: [Option<Box<Seat>>; SEATS],
    /// Where everybody was after the last steps, the newest last.
    past: VecDeque<[Option<Point>; SEATS]>,
    starts: usize,
}

impl World {
    /// Somebody is there.
    pub fn enter(&mut self, seat: usize) {
        let player = self.fresh();
        if let Some(place) = self.seats.get_mut(seat) {
            *place = Some(Box::new(Seat {
                player,
                inputs: [None; AHEAD],
                last: Input::default(),
                missed: 0,
                reload: 0,
                back_at: 0,
                way: 0.0,
            }));
        }
    }

    fn fresh(&mut self) -> Player {
        let start = STARTS[self.starts % STARTS.len()];
        self.starts += 1;
        let [x, _, z] = start;
        Player {
            body: Body::at(Point(start)),
            look: Look::of(x.atan2(z), 0.0),
            health: HEALTH,
            ..Player::default()
        }
    }

    /// Somebody is gone.
    pub fn leave(&mut self, seat: usize) {
        if let Some(place) = self.seats.get_mut(seat) {
            *place = None;
        }
    }

    /// How long a message takes to somebody and back.
    pub fn set_way(&mut self, seat: usize, seconds: f32) {
        if let Some(seat) = self.seat(seat) {
            seat.way = seconds * HZ as f32;
        }
    }

    fn seat(&mut self, seat: usize) -> Option<&mut Seat> {
        self.seats.get_mut(seat)?.as_deref_mut()
    }

    /// Somebody says what they do in some steps. The first thing said about a step counts.
    pub fn hear(&mut self, seat: usize, inputs: impl Iterator<Item = (u32, Input)>) {
        let now = self.step;
        let Some(seat) = self.seat(seat) else {
            return;
        };
        for (step, input) in inputs {
            let is_in_time = step > now && step - now <= AHEAD as u32;
            let place = &mut seat.inputs[step as usize % AHEAD];
            if is_in_time && place.is_none_or(|(known, _)| known != step) {
                *place = Some((step, input));
            }
        }
    }

    /// Calculates one step.
    pub fn tick(&mut self) -> Vec<Event> {
        self.step += 1;
        let step = self.step;
        for seat in self.seats.iter_mut().flatten() {
            seat.go(step);
        }
        for number in 0..SEATS {
            let is_over = self
                .seat(number)
                .is_some_and(|seat| seat.player.body.is_out && seat.back_at <= step);
            if is_over {
                let fresh = self.fresh();
                if let Some(seat) = self.seat(number) {
                    let Player { shots, score, .. } = seat.player;
                    seat.player = Player {
                        shots,
                        score,
                        ..fresh
                    };
                }
            }
        }
        self.past.push_back(std::array::from_fn(|number| {
            let player = self.seats[number].as_ref()?.player;
            (!player.body.is_out).then(|| player.body.place())
        }));
        if self.past.len() > PAST {
            self.past.pop_front();
        }
        // After everybody went, so that it makes no difference who sits where.
        (0..SEATS).flat_map(|number| self.shoot(number)).collect()
    }

    fn shoot(&mut self, number: usize) -> Vec<Event> {
        let Some(seat) = self.seat(number) else {
            return Vec::new();
        };
        seat.reload = seat.reload.saturating_sub(1);
        let is_ready = seat.reload == 0 && !seat.player.body.is_out;
        if !is_ready || !seat.last.buttons.has(Buttons::FIRE) {
            return Vec::new();
        }
        seat.reload = RELOAD;
        seat.player.shots = seat.player.shots.wrapping_add(1);
        let from = seat.player.body.place() + Point([0.0, EYES, 0.0]);
        let direction = seat.player.look.direction();
        // What they saw counts, but nobody sees further back than their network explains.
        let behind = f32::from(seat.last.behind) / Input::PARTS;
        let behind = behind.min(seat.way + LENIENCE);

        let wall = BLOCKS
            .iter()
            .filter_map(|block| block.hit_from(from, direction))
            .fold(f32::INFINITY, f32::min);
        let hit = (0..SEATS)
            .filter(|other| *other != number)
            .filter_map(|other| {
                let there = shape(self.place_before(other, behind)?);
                Some((other, there.hit_from(from, direction)?))
            })
            .filter(|(_, distance)| *distance < wall)
            .min_by(|one, other| one.1.total_cmp(&other.1));
        hit.map_or_else(Vec::new, |(whom, _)| self.hit(number, whom))
    }

    /// Where somebody was so many steps ago. Nowhere if they were out then or are now.
    fn place_before(&self, seat: usize, behind: f32) -> Option<Point> {
        if self.seats[seat].as_ref()?.player.body.is_out {
            return None;
        }
        let newest = self.past.len().checked_sub(1)?;
        let behind = behind.clamp(0.0, newest as f32);
        let later = newest - behind as usize;
        let after = self.past[later][seat]?;
        let before = self.past[later.saturating_sub(1)][seat].unwrap_or(after);
        Some(after.toward(before, behind.fract()))
    }

    fn hit(&mut self, by: usize, whom: usize) -> Vec<Event> {
        let back_at = self.step + PAUSE;
        let Some(other) = self.seat(whom) else {
            return Vec::new();
        };
        other.player.health = other.player.health.saturating_sub(DAMAGE);
        let is_out = other.player.health == 0;
        if is_out {
            other.player.body.is_out = true;
            other.back_at = back_at;
        }
        let mut events = vec![Event::Hit {
            by: by as u8,
            whom: whom as u8,
            is_out,
        }];
        if is_out && let Some(seat) = self.seat(by) {
            seat.player.score += 1;
            if seat.player.score >= GOAL {
                events.push(Event::Won { by: by as u8 });
                for seat in self.seats.iter_mut().flatten() {
                    seat.player.score = 0;
                }
            }
        }
        events
    }

    /// How everybody is now, for one of them.
    #[must_use]
    pub fn picture(&self, seat: usize) -> Picture {
        let own = self.seats.get(seat).and_then(Option::as_ref);
        Picture {
            step: self.step,
            missed: own.map_or(0, |seat| seat.missed),
            players: std::array::from_fn(|number| Some(self.seats[number].as_ref()?.player)),
        }
    }
}

impl Seat {
    fn go(&mut self, step: u32) {
        let known = self.inputs[step as usize % AHEAD].take();
        if let Some((_, input)) = known.filter(|(known, _)| *known == step) {
            self.last = input;
        } else {
            // They go on as they did, but never shoot without saying so.
            self.missed = self.missed.wrapping_add(1);
            self.last.buttons.0 &= !Buttons::FIRE;
        }
        self.player.body = self.player.body.step(self.last.buttons, self.last.look);
        if !self.player.body.is_out {
            self.player.look = self.last.look;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALICE: usize = 0;
    const BOB: usize = 1;

    /// Alice in one corner, and Bob in the opposite one, with the middle between them.
    fn two() -> World {
        let mut world = World::default();
        world.enter(ALICE);
        world.enter(BOB);
        world
    }

    fn put(world: &mut World, seat: usize, place: [f32; 3]) {
        world.seat(seat).unwrap().player.body = Body::at(Point(place));
    }

    fn player(world: &World, seat: usize) -> Player {
        world.picture(seat).players[seat].unwrap()
    }

    fn act(world: &mut World, seat: usize, input: Input) -> Vec<Event> {
        world.hear(seat, [(world.step + 1, input)].into_iter());
        world.tick()
    }

    fn fire(yaw: f32) -> Input {
        Input {
            buttons: Buttons(Buttons::FIRE),
            look: Look::of(yaw, 0.0),
            behind: 0,
        }
    }

    const fn hit(is_out: bool) -> Event {
        Event::Hit {
            by: ALICE as u8,
            whom: BOB as u8,
            is_out,
        }
    }

    #[test]
    fn whoever_stands_in_the_way_of_a_shot_is_hit() {
        let mut world = two();
        put(&mut world, ALICE, [6.0, 0.0, 20.0]);
        put(&mut world, BOB, [6.0, 0.0, 15.0]);

        assert_eq!(act(&mut world, ALICE, fire(0.0)), [hit(false)]);
        assert_eq!(player(&world, BOB).health, HEALTH - DAMAGE);
        // It takes a moment until the next one.
        assert_eq!(act(&mut world, ALICE, fire(0.0)), []);
    }

    #[test]
    fn nobody_is_hit_through_a_wall() {
        let mut world = two();
        put(&mut world, ALICE, [0.0, 0.0, 8.0]);
        put(&mut world, BOB, [0.0, 0.0, -8.0]);

        assert_eq!(act(&mut world, ALICE, fire(0.0)), []);
        assert_eq!(player(&world, ALICE).shots, 1);
    }

    #[test]
    fn a_shot_counts_for_what_the_shooter_saw() {
        let mut world = two();
        put(&mut world, ALICE, [6.0, 0.0, 20.0]);
        put(&mut world, BOB, [6.0, 0.0, 15.0]);
        world.tick();
        for _ in 0..12 {
            let aside = Input {
                buttons: Buttons(Buttons::RIGHT),
                ..Input::default()
            };
            act(&mut world, BOB, aside);
        }
        let late = Input {
            behind: 13 * 16,
            ..fire(0.0)
        };

        assert!(player(&world, BOB).body.place().0[0] > 6.7);
        assert_eq!(act(&mut world, ALICE, late), [hit(false)]);
    }

    #[test]
    fn nobody_shoots_further_into_the_past_than_their_network_explains() {
        let mut world = two();
        put(&mut world, ALICE, [6.0, 0.0, 20.0]);
        put(&mut world, BOB, [6.0, 0.0, 15.0]);
        world.tick();
        put(&mut world, BOB, [12.0, 0.0, 20.0]);
        for _ in 0..20 {
            world.tick();
        }
        let late = Input {
            behind: 21 * 16,
            ..fire(0.0)
        };

        assert_eq!(act(&mut world, ALICE, late), []);
        for _ in 0..RELOAD {
            world.tick();
        }
        world.set_way(ALICE, 0.3);
        let late = Input {
            behind: 30 * 16,
            ..late
        };
        assert_eq!(act(&mut world, ALICE, late), [hit(false)]);
    }

    #[test]
    fn whoever_was_hit_too_often_comes_back_somewhere_else() {
        let mut world = two();
        put(&mut world, ALICE, [6.0, 0.0, 20.0]);
        put(&mut world, BOB, [6.0, 0.0, 15.0]);
        let mut events = Vec::new();
        for _ in 0..4 * u32::from(RELOAD) {
            events.extend(act(&mut world, ALICE, fire(0.0)));
        }

        assert_eq!(events, [hit(false), hit(false), hit(false), hit(true)]);
        assert!(player(&world, BOB).body.is_out);
        assert_eq!(player(&world, ALICE).score, 1);

        for _ in 0..PAUSE {
            world.tick();
        }
        let bob = player(&world, BOB);
        assert!(!bob.body.is_out);
        assert_eq!(bob.health, HEALTH);
    }

    #[test]
    fn a_step_without_an_input_is_counted_and_nobody_stands_still_for_it() {
        let mut world = two();
        let run = Input {
            buttons: Buttons(Buttons::FORWARD | Buttons::FIRE),
            ..Input::default()
        };
        act(&mut world, ALICE, run);
        let (before, shots) = (player(&world, ALICE).body, player(&world, ALICE).shots);

        for _ in 0..2 * RELOAD {
            world.tick();
        }

        let after = player(&world, ALICE);
        assert!((before.place() - after.body.place()).length() > 0.5);
        assert_eq!(after.shots, shots);
        assert_eq!(world.picture(ALICE).missed, 2 * RELOAD);
    }

    #[test]
    fn what_was_said_first_about_a_step_counts() {
        let mut world = two();
        let run = |button| Input {
            buttons: Buttons(button),
            ..Input::default()
        };
        world.hear(ALICE, [(1, run(Buttons::LEFT))].into_iter());
        world.hear(ALICE, [(1, run(Buttons::RIGHT)), (900, run(0))].into_iter());
        let before = player(&world, ALICE).body.place();

        world.tick();

        assert!(player(&world, ALICE).body.place().0[0] < before.0[0]);
    }
}
