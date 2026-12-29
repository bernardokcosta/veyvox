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
    Codecs, DecoderOutput, Encoded, EncoderOutput, EncoderSetup, MemoryPicture, Part, Picture,
    Profile, Size, Stamp, codecs,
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

    let mut decoder = codecs.decoder().unwrap();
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

#[test]
fn a_decoder_waits_for_a_key_frame() {
    let codecs = codecs();
    let Some(mut decoder) = codecs.decoder() else {
        return;
    };
    let (tell, _pictures) = channel();
    decoder.start(Arc::new(Pictures(Mutex::new(tell)))).unwrap();

    assert!(decoder.decode(&[0, 0, 1, 0x41, 0x9a], 0, false).is_err());
}

#[test]
fn a_key_frame_comes_when_somebody_asks() {
    let codecs = codecs();
    let Some(mut encoder) = codecs.encoder(Profile::High) else {
        return;
    };
    let size = Size::new(1280, 720);
    let (tell, packets) = channel();
    encoder
        .start(
            &setup(size, Profile::High),
            Arc::new(Packets(Mutex::new(tell))),
        )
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
        "{size:?} at {rate}: {:?} in the middle, {:?} at most, {:.1} of {:.1} Mbit/s",
        times[times.len() / 2],
        times[times.len() - 1],
        f64::from(u32::try_from(bytes).unwrap()) * 8.0 / start.elapsed().as_secs_f64() / 1e6,
        f64::from(bitrate) / 1e6,
    );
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
