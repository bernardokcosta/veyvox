//! What Veyvox and the page call, and what this asks of Veyvox.
#![expect(
    unsafe_code,
    reason = "functions are called by their names, and there are no others like them"
)]

use std::cell::RefCell;

use crate::{
    body::{Buttons, Look},
    client::{Client, EVERY, Line},
    space::{BLOCKS, Block},
    wire::{Picture, read_inputs},
    world::{Event, SEATS, World},
};

const EVERYBODY: u32 = 255;
const FAST: u32 = 0;
const RELIABLE: u32 = 1;
/// The first byte of a reliable message.
const HIT: u8 = 0;
const WON: u8 = 1;

#[cfg(target_arch = "wasm32")]
mod host {
    #[link(wasm_import_module = "veyvox")]
    unsafe extern "C" {
        pub(super) fn send(seat: u32, reliable: u32, address: *const u8, length: usize);
        pub(super) fn say(address: *const u8, length: usize);
    }
}

fn send(seat: u32, reliable: u32, message: &[u8]) {
    #[cfg(target_arch = "wasm32")]
    // SAFETY: Veyvox reads the message before it returns.
    unsafe {
        host::send(seat, reliable, message.as_ptr(), message.len());
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = (seat, reliable, message);
}

fn say(json: &str) {
    #[cfg(target_arch = "wasm32")]
    // SAFETY: Veyvox reads the text before it returns.
    unsafe {
        host::say(json.as_ptr(), json.len());
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = json;
}

/// How many numbers [`page_view`] has before the others, and for each of them.
const OWN: usize = 9;
const OTHER: usize = 10;

thread_local! {
    static WORLD: RefCell<World> = RefCell::default();
    static STEPS: RefCell<u32> = const { RefCell::new(0) };
    static CLIENT: RefCell<Client> = RefCell::new(Client::new(0));
    /// What comes in, and what the page sends.
    static MESSAGE: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static VIEW: RefCell<[f32; OWN + OTHER * SEATS]> = const { RefCell::new([0.0; OWN + OTHER * SEATS]) };
}

/// Makes room for a message, and says where.
#[unsafe(no_mangle)]
pub extern "C" fn allocate(length: usize) -> *mut u8 {
    MESSAGE.with_borrow_mut(|message| {
        message.clear();
        message.resize(length, 0);
        message.as_mut_ptr()
    })
}

/// The match begins.
#[unsafe(no_mangle)]
pub extern "C" fn start(_address: *const u8, _length: usize) {}

/// Somebody is there.
#[unsafe(no_mangle)]
pub extern "C" fn enter(seat: usize, _address: *const u8, _length: usize) {
    WORLD.with_borrow_mut(|world| world.enter(seat));
}

/// Somebody is gone.
#[unsafe(no_mangle)]
pub extern "C" fn leave(seat: usize) {
    WORLD.with_borrow_mut(|world| world.leave(seat));
}

/// Somebody says what they do.
#[unsafe(no_mangle)]
pub extern "C" fn message(seat: usize, _reliable: u32, _address: *const u8, _length: usize) {
    MESSAGE.with_borrow(|message| {
        WORLD.with_borrow_mut(|world| world.hear(seat, read_inputs(message)));
    });
}

/// How long a message takes to somebody and back.
#[unsafe(no_mangle)]
pub extern "C" fn latency(seat: usize, microseconds: u32) {
    WORLD.with_borrow_mut(|world| world.set_way(seat, microseconds as f32 / 1_000_000.0));
}

/// One step.
#[unsafe(no_mangle)]
pub extern "C" fn tick() {
    let step = STEPS.with_borrow_mut(|steps| {
        *steps += 1;
        *steps
    });
    WORLD.with_borrow_mut(|world| {
        for event in world.tick() {
            match event {
                Event::Hit { by, whom, is_out } => {
                    send(EVERYBODY, RELIABLE, &[HIT, by, whom, is_out.into()]);
                }
                Event::Won { by } => {
                    send(EVERYBODY, RELIABLE, &[WON, by]);
                    say(&format!(r#"{{"won":{by}}}"#));
                }
            }
        }
        if step.is_multiple_of(EVERY) {
            for seat in 0..SEATS {
                let picture = world.picture(seat);
                if picture.players[seat].is_some() {
                    send(seat as u32, FAST, &picture.write());
                }
            }
        }
    });
}

/// The page begins, or begins again, with this seat.
#[unsafe(no_mangle)]
pub extern "C" fn page_begin(seat: usize) {
    CLIENT.set(Client::new(seat));
}

/// The message that was written to where [`allocate`] said is a picture of the server.
#[unsafe(no_mangle)]
pub extern "C" fn page_take() {
    let picture = MESSAGE.with_borrow(|message| Picture::read(message));
    if let Some(picture) = picture {
        CLIENT.with_borrow_mut(|client| client.take(picture));
    }
}

/// Goes on to now. Says how long the message is that has to be sent, or 0. It is where
/// [`page_message`] says.
#[unsafe(no_mangle)]
pub extern "C" fn page_advance(
    time: f64,
    round_trip: f64,
    jitter: f64,
    buttons: u32,
    yaw: f32,
    pitch: f32,
) -> usize {
    let line = Line {
        time,
        round_trip,
        jitter,
    };
    let (buttons, look) = (Buttons(buttons as u8), Look::of(yaw, pitch));
    let message = CLIENT.with_borrow_mut(|client| {
        let message = client.advance(line, buttons, look);
        VIEW.with_borrow_mut(|view| show(client, buttons, look, view));
        message
    });
    let message = message.unwrap_or_default();
    let length = message.len();
    MESSAGE.set(message);
    length
}

/// Where the message of [`page_advance`] is.
#[unsafe(no_mangle)]
pub extern "C" fn page_message() -> *const u8 {
    MESSAGE.with_borrow(Vec::as_ptr)
}

/// What stands in the arena: [`page_block_count`] times the lowest and the highest corner.
#[unsafe(no_mangle)]
pub extern "C" fn page_blocks() -> *const Block {
    BLOCKS.as_ptr()
}

/// How many there are.
#[unsafe(no_mangle)]
pub extern "C" fn page_block_count() -> usize {
    BLOCKS.len()
}

/// What to draw, as numbers: first the own place (3), health, shots, score, whether they are
/// out, how many corrections there were and how many steps they are ahead. Then for each seat
/// whether somebody is there, their place (3), yaw and pitch in radians, health, shots, score
/// and whether they are out.
#[unsafe(no_mangle)]
pub extern "C" fn page_view() -> *const f32 {
    VIEW.with_borrow(|view| view.as_ptr())
}

fn show(client: &Client, buttons: Buttons, look: Look, view: &mut [f32]) {
    let turn = std::f32::consts::TAU / 65_536.0;
    let is_so = |so: bool| f32::from(u8::from(so));
    let (own, others) = view.split_at_mut(OWN);
    let player = client.own().unwrap_or_default();
    own[..3].copy_from_slice(&client.place(buttons, look).0);
    own[3..].copy_from_slice(&[
        player.health.into(),
        player.shots.into(),
        player.score.into(),
        is_so(player.body.is_out),
        client.corrections() as f32,
        client.lead() as f32,
    ]);
    let (others, _) = others.as_chunks_mut::<OTHER>();
    for (to, shown) in others.iter_mut().zip(client.others()) {
        *to = shown.map_or([0.0; OTHER], |it| {
            let [x, y, z] = it.place.0;
            let player = it.player;
            [
                1.0,
                x,
                y,
                z,
                f32::from(player.look.yaw) * turn,
                f32::from(player.look.pitch) * turn,
                player.health.into(),
                player.shots.into(),
                player.score.into(),
                is_so(player.body.is_out),
            ]
        });
    }
}
