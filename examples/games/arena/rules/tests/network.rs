//! A match over a network that is as bad as real ones: late, uneven, and it loses messages.
#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "a test ends with the first thing that is wrong, and its numbers are small"
)]

use arena_rules::{
    Client, World,
    body::{Buttons, HZ, Look},
    client::{EVERY, Line},
    wire::{Picture, read_inputs},
    world::{Event, Player},
};

const ALICE: usize = 0;
const BOB: usize = 1;
/// The page draws so often.
const FRAMES: u32 = 144;

#[derive(Debug, Clone, Copy)]
struct Network {
    /// One way, in milliseconds.
    way: f64,
    /// At most so much more.
    jitter: f64,
    /// Of a hundred messages.
    loses: u64,
}

/// The same chances every time.
struct Chance(u64);

impl Chance {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// When a message that is sent now arrives, if it does.
    fn arrives(&mut self, now: f64, network: Network) -> Option<f64> {
        let (late, lost) = (self.next() % 1000, self.next() % 100);
        (lost >= network.loses).then_some(now + network.way + network.jitter * late as f64 / 1000.0)
    }
}

/// What happened.
#[derive(Default)]
struct Report {
    events: Vec<Event>,
    shots: u8,
    corrections: u32,
    /// Steps without an input, after the first second.
    missed: u8,
    /// How much further than a step of somebody else one picture of them went, at most.
    jump: f32,
    /// How long it took from a key until the player went, in milliseconds.
    answer: f64,
}

type Act<'a> = &'a dyn Fn(f64, &Client) -> (Buttons, Look);

/// Plays so many seconds. The two do what `acts` say.
fn play(seconds: u32, network: Network, acts: [Act<'_>; 2]) -> Report {
    let mut chance = Chance(0x5EED);
    let mut world = World::default();
    let mut clients = [Client::new(ALICE), Client::new(BOB)];
    let mut to_server: Vec<(f64, usize, Vec<u8>)> = Vec::new();
    let mut to_pages: Vec<(f64, usize, Vec<u8>)> = Vec::new();
    world.enter(ALICE);
    // From the sixth place on Bob is seen wherever he runs.
    for _ in 0..6 {
        world.enter(BOB);
    }
    for seat in [ALICE, BOB] {
        world.set_way(seat, (2.0 * network.way + network.jitter) as f32 / 1000.0);
    }

    let mut report = Report::default();
    let (mut steps, mut seen, mut pressed) = (0, None, None);
    for frame in 0..seconds * FRAMES {
        let now = f64::from(frame) * 1000.0 / f64::from(FRAMES);
        while f64::from(steps + 1) * 1000.0 / f64::from(HZ) <= now {
            let at = f64::from(steps + 1) * 1000.0 / f64::from(HZ);
            for (_, seat, message) in to_server.extract_if(.., |it| it.0 <= at) {
                world.hear(seat, read_inputs(&message));
            }
            report.events.extend(world.tick());
            steps += 1;
            if steps % EVERY == 0 {
                for seat in [ALICE, BOB] {
                    if let Some(then) = chance.arrives(at, network) {
                        to_pages.push((then, seat, world.picture(seat).write()));
                    }
                }
            }
        }
        let is_out = |event: &Event| matches!(event, Event::Hit { is_out: true, .. });
        if report.events.iter().any(is_out) {
            break;
        }
        if now < 1000.0 {
            report.missed = world.picture(BOB).missed;
        }
        for (_, seat, message) in to_pages.extract_if(.., |it| it.0 <= now) {
            clients[seat].take(Picture::read(&message).unwrap());
        }
        let line = Line {
            time: now,
            round_trip: 2.0 * network.way + network.jitter,
            jitter: network.jitter / 2.0,
        };
        for seat in [ALICE, BOB] {
            let (buttons, look) = acts[seat](now, &clients[seat]);
            let before = clients[seat].place(buttons, look);
            if let Some(message) = clients[seat].advance(line, buttons, look)
                && let Some(then) = chance.arrives(now, network)
            {
                to_server.push((then, seat, message));
            }
            let has_gone = (clients[seat].place(buttons, look) - before).length() > 0.0;
            if seat == BOB && buttons != Buttons::default() && pressed.is_none() {
                pressed = Some(now);
            }
            if seat == BOB && has_gone && report.answer == 0.0 {
                report.answer = pressed.map_or(0.0, |then| now - then);
            }
        }
        // The first second is for finding out how the network is.
        let bob = clients[ALICE].others()[BOB].filter(|_| now > 1000.0);
        if let (Some(before), Some(now)) = (seen, bob) {
            let now: arena_rules::client::Shown = now;
            let way: arena_rules::space::Point = now.place - before;
            report.jump = report.jump.max(way.length());
        }
        seen = bob.map(|bob| bob.place);
    }
    let alice: Player = world.picture(ALICE).players[ALICE].unwrap();
    report.shots = alice.shots;
    report.corrections = clients[BOB].corrections();
    report.missed = world.picture(BOB).missed - report.missed;
    report
}

fn stand(_: f64, _: &Client) -> (Buttons, Look) {
    Default::default()
}

/// From one side to the other along a wall, and back.
fn run(now: f64, _: &Client) -> (Buttons, Look) {
    let button = match now as u64 / 1000 {
        0 => 0,
        second if second % 4 < 2 => Buttons::LEFT,
        _ => Buttons::RIGHT,
    };
    (Buttons(button), Look::default())
}

/// Shoots from some time on at the one who is seen.
fn hunt(from: f64, now: f64, own: &Client) -> (Buttons, Look) {
    let here = own.place(Buttons::default(), Look::default());
    let Some(there) = own.others()[BOB].filter(|it| !it.player.body.is_out) else {
        return stand(now, own);
    };
    let [x, _, z] = (there.place - here).0;
    let button = if now > from { Buttons::FIRE } else { 0 };
    // A little down, from the eyes to the body.
    let look = Look::of((-x).atan2(-z), (-0.7_f32).atan2(x.hypot(z)));
    (Buttons(button), look)
}

const AT_HOME: Network = Network {
    way: 0.5,
    jitter: 0.2,
    loses: 0,
};
const GOOD: Network = Network {
    way: 15.0,
    jitter: 3.0,
    loses: 0,
};
const FAR: Network = Network {
    way: 60.0,
    jitter: 8.0,
    loses: 1,
};
const BAD: Network = Network {
    way: 45.0,
    jitter: 30.0,
    loses: 5,
};

const NETWORKS: [Network; 4] = [AT_HOME, GOOD, FAR, BAD];

#[test]
fn a_player_goes_at_once_and_is_never_put_back() {
    for network in NETWORKS {
        let report = play(10, network, [&stand, &run]);

        // With the next picture, whatever the network is like.
        let frame = 1000.0 / f64::from(FRAMES);
        assert!(
            report.answer < frame + 0.01,
            "{network:?}: {}",
            report.answer
        );
        assert_eq!(report.corrections, 0, "{network:?}");
        assert_eq!(report.missed, 0, "{network:?}");
    }
}

#[test]
fn others_run_without_jumps() {
    for network in NETWORKS {
        let report = play(10, network, [&stand, &run]);

        // 7 meters a second, 144 times a second, and a little for the clock that is put right.
        assert!(report.jump < 0.06, "{network:?}: {}", report.jump);
    }
}

#[test]
fn whoever_aims_at_what_they_see_hits_it() {
    for network in NETWORKS {
        let (mut hits, mut shots) = (0, 0);
        for turn in 0..12 {
            let from = 1500.0 + 430.0 * f64::from(turn);
            let hunt = |now: f64, own: &Client| hunt(from, now, own);
            let report = play(12, network, [&hunt, &run]);
            shots += u32::from(report.shots);
            hits += report.events.len();
        }

        assert!(shots >= 48, "{hits} of {shots}");
        assert!(
            hits * 100 >= shots as usize * 95,
            "{network:?}: {hits} of {shots}"
        );
    }
}
