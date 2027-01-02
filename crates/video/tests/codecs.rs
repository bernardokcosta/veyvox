//! The codecs of this computer, with real pictures. Computers without any have nothing to
//! show here, as those that CI runs on.

#![expect(clippy::unwrap_used, reason = "tests")]

use std::{
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use rstest::rstest;
use veyvox_video::{
    Codecs, DecoderOutput, Encoded, Encoder, EncoderOutput, EncoderSetup, MemoryPicture, Part,
    Picture, Profile, Size, Stamp, codecs,
};

const LONG: Duration = Duration::from_secs(5);

/// Bars that are brighter to the right, with some colour, moved by the number.
fn picture(size: Size, number: u32) -> Arc<dyn Picture> {
    let mut picture = MemoryPicture::new(size);
    let planes = picture.planes_mut();
    for line in planes.y.chunks_mut(planes.y_stride) {
        for (pixel, x) in line.iter_mut().zip(0..) {
            *pixel = u8::try_from(40 + ((x + number * 4) / 16 * 8) % 160).unwrap();
        }
    }
    planes.u.fill(100);
    planes.v.fill(160);
    Arc::new(picture)
}

/// What came out of an encoder.
struct Packet {
    rtp: u32,
    size: Size,
    is_key: bool,
    bytes: Vec<u8>,
}

struct Packets(Mutex<Sender<Option<Packet>>>);

impl EncoderOutput for Packets {
    fn encoded(&self, picture: Encoded<'_>) {
        let packet = Packet {
            rtp: picture.stamp.rtp,
            size: picture.size,
            is_key: picture.is_key,
            bytes: picture.bytes.to_vec(),
        };
        self.0.lock().send(Some(packet)).unwrap();
    }

    fn dropped(&self, _: Stamp) {
        self.0.lock().send(None).unwrap();
    }
}

struct Pictures(Mutex<Sender<(Arc<dyn Picture>, u32)>>);

impl DecoderOutput for Pictures {
    fn decoded(&self, picture: Arc<dyn Picture>, rtp: u32) {
        self.0.lock().send((picture, rtp)).unwrap();
    }
}

fn setup(size: Size, profile: Profile) -> EncoderSetup {
    EncoderSetup {
        size,
        rate: 60,
        bitrate: 8_000_000,
        is_screen: true,
        profile,
    }
}

fn stamp(number: u32) -> Stamp {
    Stamp {
        rtp: number * 1500,
        render_ms: i64::from(number) * 1000 / 60,
        ntp_ms: 0,
    }
}

/// Encodes pictures of one size as another and says what came out.
fn encoded(codecs: &dyn Codecs, setup: &EncoderSetup, from: Size, count: u32) -> Vec<Packet> {
    let mut encoder = codecs.encoder(setup.profile).unwrap();
    let (tell, packets) = channel();
    encoder
        .start(setup, Arc::new(Packets(Mutex::new(tell))))
        .unwrap();
    (0..count)
        .map(|number| {
            encoder
                .encode(picture(from, number), stamp(number), number == 0)
                .unwrap();
            next(&packets)
        })
        .collect()
}

fn next(packets: &Receiver<Option<Packet>>) -> Packet {
    packets.recv_timeout(LONG).unwrap().unwrap()
}

/// How far apart the brightness of two pictures is, in the middle of all pixels.
fn distance(one: &dyn Picture, other: &dyn Picture) -> f64 {
    let read = |picture: &dyn Picture| MemoryPicture::copy_of(picture).unwrap();
    let (one, other) = (read(one), read(other));
    let (one, other) = (one.planes().unwrap(), other.planes().unwrap());
    let sum: u32 = [(one.y, other.y), (one.u, other.u), (one.v, other.v)]
        .into_iter()
        .flat_map(|(one, other)| one.iter().zip(other))
        .map(|(one, other)| u32::from(one.abs_diff(*other)))
        .sum();
    let count = one.y.len() + one.u.len() + one.v.len();
    f64::from(sum) / f64::from(u32::try_from(count).unwrap())
}

#[rstest]
#[case::as_it_is(Size::new(1920, 1080), Size::new(1920, 1080), Profile::High)]
#[case::smaller(Size::new(1920, 1080), Size::new(960, 540), Profile::High)]
#[case::for_everybody(
    Size::new(1280, 720),
    Size::new(1280, 720),
    Profile::ConstrainedBaseline
)]
#[case::with_h265(Size::new(1920, 1080), Size::new(1920, 1080), Profile::Hevc)]
#[case::smaller_with_h265(Size::new(1920, 1080), Size::new(960, 540), Profile::Hevc)]
fn a_picture_survives_the_way_through_the_card(
    #[case] from: Size,
    #[case] to: Size,
    #[case] profile: Profile,
) {
    let codecs = codecs();
    if !codecs.encodes().contains(&profile) || !codecs.decodes().contains(&profile) {
        return;
    }

    let packets = encoded(&*codecs, &setup(to, profile), from, 8);
    assert!(packets[0].is_key);
    assert!(packets[1..].iter().all(|packet| !packet.is_key));

    let mut decoder = codecs.decoder(profile).unwrap();
    let (tell, pictures) = channel();
    decoder.start(Arc::new(Pictures(Mutex::new(tell)))).unwrap();
    for (packet, number) in packets.iter().zip(0..) {
        assert_eq!((packet.rtp, packet.size), (stamp(number).rtp, to));
        decoder
            .decode(&packet.bytes, packet.rtp, packet.is_key)
            .unwrap();
        let (seen, rtp) = pictures.recv_timeout(LONG).expect("each comes out at once");
        assert_eq!((seen.size(), rtp), (to, packet.rtp));

        let meant = picture(from, number).part(Part::all(from), to);
        let away = distance(&*seen, &*meant);
        assert!(away < 4.0, "picture {number} is {away} away");
    }
}

#[rstest]
#[case::of_h264(Profile::High, &[0, 0, 1, 0x41, 0x9a])]
#[case::of_h265(Profile::Hevc, &[0, 0, 1, 0x02, 1, 0x9a])]
fn a_decoder_waits_for_a_key_frame(#[case] profile: Profile, #[case] later: &[u8]) {
    let codecs = codecs();
    let Some(mut decoder) = codecs.decoder(profile) else {
        return;
    };
    let (tell, _pictures) = channel();
    decoder.start(Arc::new(Pictures(Mutex::new(tell)))).unwrap();

    assert!(decoder.decode(later, 0, false).is_err());
}

#[rstest]
fn a_key_frame_comes_when_somebody_asks(#[values(Profile::High, Profile::Hevc)] profile: Profile) {
    let codecs = codecs();
    let Some(mut encoder) = codecs.encoder(profile) else {
        return;
    };
    let size = Size::new(1280, 720);
    let (tell, packets) = channel();
    encoder
        .start(&setup(size, profile), Arc::new(Packets(Mutex::new(tell))))
        .unwrap();
    let keys: Vec<bool> = (0..6)
        .map(|number| {
            encoder
                .encode(picture(size, number), stamp(number), number == 4)
                .unwrap();
            next(&packets).is_key
        })
        .collect();

    assert_eq!(keys, [true, false, false, false, true, false]);
}

/// Not a check, but how the encoder does: `cargo test -p veyvox-video --release --test codecs
/// -- --ignored --nocapture`.
#[rstest]
#[case::whole(Size::new(1920, 1080), 60, Profile::High)]
#[case::for_everybody(Size::new(1920, 1080), 60, Profile::ConstrainedBaseline)]
#[case::with_h265(Size::new(1920, 1080), 60, Profile::Hevc)]
#[case::slow(Size::new(1920, 1080), 10, Profile::High)]
#[ignore = "a measurement"]
fn how_fast_and_how_large(#[case] size: Size, #[case] rate: u32, #[case] profile: Profile) {
    let bitrate = 8_000_000;
    let codecs = codecs();
    let Some(mut encoder) = codecs.encoder(profile) else {
        return;
    };
    let (tell, packets) = channel();
    encoder
        .start(
            &EncoderSetup {
                bitrate,
                ..setup(size, profile)
            },
            Arc::new(Packets(Mutex::new(tell))),
        )
        .unwrap();
    encoder.set_rate(bitrate, f64::from(rate));
    let pictures: Vec<_> = (0..16).map(|number| noise(size, number)).collect();

    let (start, count) = (Instant::now(), rate * 5);
    let (mut times, mut bytes) = (Vec::new(), 0);
    for number in 0..count {
        let due = start + Duration::from_secs_f64(f64::from(number) / f64::from(rate));
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        let given = Instant::now();
        let stamp = Stamp {
            rtp: number,
            render_ms: i64::from(number * 1000 / rate),
            ntp_ms: 0,
        };
        encoder
            .encode(Arc::clone(&pictures[number as usize % 16]), stamp, false)
            .unwrap();
        if let Some(packet) = packets.recv_timeout(LONG).unwrap() {
            times.push(given.elapsed());
            bytes += packet.bytes.len();
        }
    }
    times.sort();
    println!(
        "{profile:?} {size:?} at {rate}: {:?} in the middle, {:?} at most, {:.1} of {:.1} Mbit/s",
        times[times.len() / 2],
        times[times.len() - 1],
        f64::from(u32::try_from(bytes).unwrap()) * 8.0 / start.elapsed().as_secs_f64() / 1e6,
        f64::from(bitrate) / 1e6,
    );
}

/// Not a check, but something to run beside one: keeps the video part of the card as busy as a
/// browser does that plays a film in 4K, for so many seconds (`VEYVOX_BUSY`).
#[test]
#[ignore = "only makes work"]
fn busy() {
    const COUNT: u32 = 24;
    let seconds = std::env::var("VEYVOX_BUSY").map_or(10, |it| it.parse().unwrap());
    let size = Size::new(3840, 2160);
    let codecs = codecs();
    let profile = Profile::Hevc;
    let (Some(mut encoder), Some(mut decoder)) = (codecs.encoder(profile), codecs.decoder(profile))
    else {
        return;
    };
    let setup = EncoderSetup {
        bitrate: 40_000_000,
        ..setup(size, profile)
    };
    let (tell, packets) = channel();
    encoder
        .start(&setup, Arc::new(Packets(Mutex::new(tell))))
        .unwrap();
    let film: Vec<_> = (0..COUNT)
        .map(|number| {
            encoder
                .encode(noise(size, number % 4), stamp(number), false)
                .unwrap();
            next(&packets)
        })
        .collect();
    drop(encoder);

    let (tell, pictures) = channel();
    decoder.start(Arc::new(Pictures(Mutex::new(tell)))).unwrap();
    let start = Instant::now();
    for number in 0..seconds * 60 {
        let due = start + Duration::from_secs_f64(f64::from(number) / 60.0);
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        let packet = &film[(number % COUNT) as usize];
        decoder
            .decode(&packet.bytes, number * 1500, packet.is_key)
            .unwrap();
        pictures.recv_timeout(LONG).unwrap();
    }
    println!("busy for {:?} instead of {seconds} s", start.elapsed());
}

/// Not a check, but how much of a picture is left at a bitrate, see above for how to run it.
/// More decibels are better; from about 40 on nobody sees a difference.
#[rstest]
#[ignore = "a measurement"]
fn how_good(
    #[values(Profile::High, Profile::Hevc)] profile: Profile,
    #[values(3_000_000, 6_000_000, 10_000_000)] bitrate: u32,
) {
    const COUNT: u32 = 120;
    /// The first pictures are about how it begins.
    const SKIPPED: usize = 30;
    /// From here on something else is seen, as when somebody opens a door in a game.
    const CUT: u32 = 90;

    let codecs = codecs();
    let (Some(mut encoder), Some(mut decoder)) = (codecs.encoder(profile), codecs.decoder(profile))
    else {
        return;
    };
    let size = Size::new(1920, 1080);
    let world = World::new();
    let (tell, packets) = channel();
    let setup = EncoderSetup {
        bitrate,
        ..setup(size, profile)
    };
    encoder
        .start(&setup, Arc::new(Packets(Mutex::new(tell))))
        .unwrap();
    encoder.set_rate(bitrate, 60.0);
    let (tell, pictures) = channel();
    decoder.start(Arc::new(Pictures(Mutex::new(tell)))).unwrap();

    let (mut quality, mut sizes, mut spent) = (Vec::new(), Vec::new(), Duration::ZERO);
    for number in 0..COUNT {
        let picture = world.seen(size, number + if number < CUT { 0 } else { 700 });
        let given = Instant::now();
        encoder
            .encode(Arc::clone(&picture), stamp(number), false)
            .unwrap();
        let packet = next(&packets);
        spent += given.elapsed();
        sizes.push(packet.bytes.len());
        decoder
            .decode(&packet.bytes, packet.rtp, packet.is_key)
            .unwrap();
        let (seen, _) = pictures.recv_timeout(LONG).unwrap();
        quality.push(decibels(&*picture, &*seen));
    }
    let later = &quality[SKIPPED..];
    let middle = later.iter().sum::<f64>() / f64::from(u32::try_from(later.len()).unwrap());
    let worst = later.iter().copied().fold(f64::INFINITY, f64::min);
    let count_of = |bytes: usize| f64::from(u32::try_from(bytes).unwrap());
    let bytes = count_of(sizes.iter().sum());
    let largest = count_of(sizes[SKIPPED..].iter().copied().max().unwrap());
    let largest = largest / (f64::from(bitrate) / 8.0 / 60.0);
    println!(
        "{profile:?} at {:.0} Mbit/s: {middle:.1} dB, {worst:.1} at worst, {:.1} Mbit/s, the \
         largest as {largest:.1} usual ones, {:.1} ms",
        f64::from(bitrate) / 1e6,
        bytes * 8.0 * 60.0 / f64::from(COUNT) / 1e6,
        spent.as_secs_f64() * 1e3 / f64::from(COUNT),
    );
}

/// How much a picture is like another in its brightness.
fn decibels(one: &dyn Picture, other: &dyn Picture) -> f64 {
    let read = |picture: &dyn Picture| MemoryPicture::copy_of(picture).unwrap();
    let (one, other) = (read(one), read(other));
    let (one, other) = (one.planes().unwrap(), other.planes().unwrap());
    let sum: u64 = one
        .y
        .iter()
        .zip(other.y)
        .map(|(one, other)| u64::from(one.abs_diff(*other)).pow(2))
        .sum();
    let mean = f64::from(u32::try_from(sum / 1000).unwrap())
        / (f64::from(u32::try_from(one.y.len()).unwrap()) / 1000.0);
    10.0 * (255.0_f64.powi(2) / mean.max(1e-3)).log10()
}

/// Ground with large and small shapes, as in a game, over which somebody walks.
struct World(Vec<u8>);

impl World {
    /// Its sides, in pixels.
    const SIDE: u32 = 2048;

    fn new() -> Self {
        let random = |x: u32, y: u32, layer: u32| {
            let mut value = x.wrapping_mul(0x9E37_79B1) ^ y.wrapping_mul(0x85EB_CA77) ^ layer;
            value = (value ^ (value >> 15)).wrapping_mul(0x2C1B_3C6D);
            f64::from((value ^ (value >> 12)) % 256)
        };
        let smooth = |x: u32, y: u32, step: u32| {
            let cells = Self::SIDE / step;
            let (left, top) = (x / step, y / step);
            let part = |value: u32| {
                let part = f64::from(value % step) / f64::from(step);
                part * part * (3.0 - 2.0 * part)
            };
            let (across, down) = (part(x), part(y));
            let corner = |right, below| random((left + right) % cells, (top + below) % cells, step);
            let line = |below| corner(0, below) * (1.0 - across) + corner(1, below) * across;
            line(0) * (1.0 - down) + line(1) * down
        };
        let places = (0..Self::SIDE).flat_map(|y| (0..Self::SIDE).map(move |x| (x, y)));
        let all = places.map(|(x, y)| {
            let value = 0.5 * smooth(x, y, 256) + 0.25 * smooth(x, y, 32) + 0.25 * smooth(x, y, 4);
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "it is between 16 and 235"
            )]
            let value = (16.0 + value * 0.85) as u8;
            value
        });
        Self(all.collect())
    }

    /// What is seen of it at a moment: it moves, and something moves over it.
    fn seen(&self, size: Size, number: u32) -> Arc<dyn Picture> {
        let mut picture = MemoryPicture::new(size);
        let planes = picture.planes_mut();
        for (line, y) in planes.y.chunks_mut(planes.y_stride).zip(0..) {
            for (pixel, x) in line.iter_mut().zip(0..) {
                let is_over = (x + number * 9) % 480 < 90 && (y + number * 2) % 360 < 120;
                let (x, y) = if is_over {
                    (x * 3, y * 3)
                } else {
                    (x + number * 5, y + number * 3)
                };
                let place = (y % Self::SIDE) * Self::SIDE + x % Self::SIDE;
                *pixel = self.0[place as usize];
            }
        }
        planes.u.fill(120);
        planes.v.fill(135);
        Arc::new(picture)
    }
}

/// Something like a game: hard to make small.
fn noise(size: Size, number: u32) -> Arc<dyn Picture> {
    let mut picture = MemoryPicture::new(size);
    let mut random = number.wrapping_mul(7919) | 1;
    for (pixel, place) in picture.planes_mut().y.iter_mut().zip(0_u32..) {
        if place % 4 == 0 {
            random ^= random << 13;
            random ^= random >> 17;
            random ^= random << 5;
        }
        let bar = (place % size.width + number * 12) / 8 % 100;
        *pixel = u8::try_from(40 + bar + random % 32).unwrap();
    }
    Arc::new(picture)
}

/// What came before says how much room there is for a picture, and the encoder is told so together
/// with the wish for a key frame.
#[rstest]
fn a_key_frame_comes_whatever_was_before_it(
    #[values(Profile::High, Profile::Hevc)] profile: Profile,
    #[values(1, 2, 60)] pause: u32,
) {
    let codecs = codecs();
    let Some(mut encoder) = codecs.encoder(profile) else {
        return;
    };
    let size = Size::new(1920, 1080);
    let (tell, packets) = channel();
    encoder
        .start(&setup(size, profile), Arc::new(Packets(Mutex::new(tell))))
        .unwrap();
    encoder.set_rate(3_000_000, 60.0);
    let mut at = 0;
    for number in 0..12 {
        let is_key = number % 4 == 3;
        at += if is_key { pause } else { 1 };
        encoder
            .encode(noise(size, number), stamp(at), is_key)
            .unwrap();
        let packet = packets.recv_timeout(LONG).unwrap();
        let came = packet.map(|packet| packet.is_key);
        assert!(!is_key || came == Some(true), "{number}: {came:?}");
    }
}

/// A screen on which nothing happened begins to move, as when somebody scrolls. Until whoever
/// sends it has counted the pictures again, which takes WebRTC up to a second, the encoder
/// still believes that there are few. What it makes has to fit through all the same: what does
/// not waits in front of everything that follows, and the picture stands still.
#[rstest]
fn a_screen_that_begins_to_move_takes_no_more_than_there_is(
    #[values(Profile::High, Profile::Hevc)] profile: Profile,
) {
    const BITRATE: u32 = 8_000_000;
    const RATE: u32 = 60;
    const MOVING: u32 = 45;

    let codecs = codecs();
    let Some(mut encoder) = codecs.encoder(profile) else {
        return;
    };
    let size = Size::new(1920, 1080);
    let world = World::new();
    let (tell, packets) = channel();
    let setup = EncoderSetup {
        bitrate: BITRATE,
        ..setup(size, profile)
    };
    encoder
        .start(&setup, Arc::new(Packets(Mutex::new(tell))))
        .unwrap();
    encoder.set_rate(BITRATE, f64::from(RATE));
    let encode = |encoder: &mut Box<dyn Encoder>, seen: u32, at: u32| {
        encoder
            .encode(world.seen(size, seen), stamp(at), false)
            .unwrap();
        next(&packets).bytes.len()
    };
    for number in 0..RATE {
        encode(&mut encoder, number, number);
    }
    // One picture a second, and nothing in it changes.
    encoder.set_rate(BITRATE, 1.0);
    for number in 1..=4 {
        encode(&mut encoder, RATE, number * RATE + RATE);
    }

    let began = 5 * RATE + RATE;
    let sizes: Vec<usize> = (0..MOVING)
        .map(|number| encode(&mut encoder, RATE + 10 + number, began + number))
        .collect();
    let bits = f64::from(u32::try_from(sizes.iter().sum::<usize>()).unwrap()) * 8.0;
    let agreed = f64::from(BITRATE) * f64::from(MOVING) / f64::from(RATE);
    println!(
        "{profile:?}: {:.2} of what was agreed, {sizes:?}",
        bits / agreed
    );
    assert!(
        bits < agreed * 1.5,
        "{:.2} of what was agreed",
        bits / agreed
    );
}
