//! What the devices of this computer do. Nothing is played but silence, and nothing of what
//! is heard is kept or shown but how loud it was.
//!
//! `cargo test -p veyvox-audio --release --test this_computer -- --ignored --nocapture --test-threads 1`

use std::{
    sync::mpsc,
    thread::sleep,
    time::{Duration, Instant},
};

use veyvox_audio::{
    Loopback, Microphone, MonoPiece, PIECE, Problem, ProcessId, Purpose, Speakers, devices::Devices,
};
use veyvox_voice::{Gate, GateSetup, Isolation, Meter, Volume};

const LISTEN: Duration = Duration::from_secs(2);

/// What was noticed about each piece.
struct Notes {
    at: Instant,
    latency: Duration,
    level: f32,
}

fn report(name: &str, begun: Instant, opened: Instant, notes: &[Notes]) {
    let milliseconds = |time: Duration| time.as_secs_f64() * 1000.0;
    let mut gaps: Vec<f64> = notes
        .windows(2)
        .map(|two| milliseconds(two[1].at - two[0].at))
        .collect();
    let mut latencies: Vec<f64> = notes.iter().map(|n| milliseconds(n.latency)).collect();
    gaps.sort_by(f64::total_cmp);
    latencies.sort_by(f64::total_cmp);
    let of = |all: &[f64]| {
        let at = |share: usize| {
            all.get(all.len() * share / 100)
                .copied()
                .unwrap_or(f64::NAN)
        };
        format!(
            "{:.1} / {:.1} / {:.1} / {:.1}",
            at(0),
            at(50),
            at(99),
            all.last().copied().unwrap_or(f64::NAN)
        )
    };
    let loudest = notes.iter().map(|n| n.level).fold(-100.0, f32::max);
    println!("{name}:");
    println!("  open after {:.0} ms", milliseconds(opened - begun));
    if let Some(first) = notes.first() {
        println!(
            "  first piece after {:.0} ms",
            milliseconds(first.at - begun)
        );
    }
    println!(
        "  {} pieces in {:.0} ms",
        notes.len(),
        milliseconds(begun.elapsed())
    );
    println!(
        "  ms between pieces, least / middle / 99 % / most: {}",
        of(&gaps)
    );
    println!("  latency in ms, the same: {}", of(&latencies));
    println!("  loudest: {loudest:.0} dBFS");
}

fn ended(name: &'static str) -> impl FnOnce(Problem) + Send {
    move |problem| println!("{name} ended: {problem:?}")
}

#[test]
#[ignore = "takes time"]
fn a_voice_is_worked_on_in_a_small_part_of_a_piece() {
    const PIECES: u16 = 2_000;

    let mut isolation = Isolation::new();
    let mut volume = Volume::new(150);
    let mut gate = Gate::new(GateSetup {
        threshold: -50.0,
        mutes: true,
    });
    let mut turn = 0.0_f32;
    let mut times = [Duration::ZERO; 2];
    let mut longest = Duration::ZERO;
    for _ in 0..PIECES {
        let mut piece = [0.0; PIECE];
        for sample in &mut piece {
            turn = (turn + 0.02) % std::f32::consts::TAU;
            *sample = 0.1 * turn.sin();
        }
        let begun = Instant::now();
        isolation.process(&mut piece);
        let isolated = begun.elapsed();
        volume.process(&mut piece);
        gate.process(&mut piece);
        times[0] += isolated;
        times[1] += begun.elapsed().saturating_sub(isolated);
        longest = longest.max(isolated);
    }

    let [isolation, rest] = times.map(|time| time / u32::from(PIECES));
    println!("isolation {isolation:?} (most {longest:?}), volume and gate {rest:?} a piece");
    assert!(isolation + rest < Duration::from_millis(2));
}

#[test]
#[ignore = "needs devices"]
fn devices_are_listed() {
    let begun = Instant::now();
    let devices = Devices::list().unwrap();
    println!("listed after {:?}", begun.elapsed());
    for (kind, list) in [
        ("microphone", &devices.microphones),
        ("speakers", &devices.speakers),
    ] {
        println!("{} {kind}", list.len());
        assert!(list.iter().filter(|device| device.is_default).count() <= 1);
        assert!(list.iter().all(|d| !d.id.is_empty() && !d.name.is_empty()));
    }
    assert_eq!(Devices::list().unwrap(), devices);
}

#[test]
#[ignore = "opens the microphone"]
fn a_microphone_is_heard() {
    let (tell, told) = mpsc::channel();
    let mut meter = Meter::new();
    let begun = Instant::now();
    let microphone = Microphone::open(
        None,
        move |piece: &mut MonoPiece, heard| {
            meter.hear(piece.iter().copied());
            let _ = tell.send(Notes {
                at: Instant::now(),
                latency: heard.latency,
                level: meter.level(),
            });
        },
        ended("microphone"),
    )
    .unwrap();
    let opened = Instant::now();
    sleep(LISTEN);
    let notes: Vec<Notes> = told.try_iter().collect();
    report("microphone", begun, opened, &notes);
    let closing = Instant::now();
    drop(microphone);
    println!("  closed after {:?}", closing.elapsed());
    assert!(told.iter().count() < 10, "nothing comes after it is closed");
}

#[test]
#[ignore = "opens the speakers"]
fn speakers_play_silence() {
    let (tell, told) = mpsc::channel();
    let begun = Instant::now();
    let speakers = Speakers::open(
        None,
        Purpose::Call,
        move |_, played| {
            let _ = tell.send(Notes {
                at: Instant::now(),
                latency: played.latency,
                level: -100.0,
            });
        },
        ended("speakers"),
    )
    .unwrap();
    let opened = Instant::now();
    sleep(LISTEN);
    let notes: Vec<Notes> = told.try_iter().collect();
    report("speakers", begun, opened, &notes);
    let closing = Instant::now();
    drop(speakers);
    println!("  closed after {:?}", closing.elapsed());
}

#[test]
#[ignore = "hears what the computer plays"]
fn what_is_played_is_heard() {
    let (tell, told) = mpsc::channel();
    let mut meter = Meter::new();
    let begun = Instant::now();
    let loopback = Loopback::open(
        ProcessId::own(),
        move |piece| {
            meter.hear(piece.iter().copied());
            let _ = tell.send(Notes {
                at: Instant::now(),
                latency: Duration::ZERO,
                level: meter.level(),
            });
        },
        ended("loopback"),
    )
    .unwrap();
    let opened = Instant::now();
    sleep(LISTEN);
    let notes: Vec<Notes> = told.try_iter().collect();
    report("loopback", begun, opened, &notes);
    let closing = Instant::now();
    drop(loopback);
    println!("  closed after {:?}", closing.elapsed());
}

#[test]
#[ignore = "needs a sound system"]
fn a_device_that_is_not_there_is_missing() {
    let microphone = Microphone::open(Some("nothing"), |_, _| {}, |_| {});
    let speakers = Speakers::open(Some("nothing"), Purpose::Call, |_, _| {}, |_| {});

    assert_eq!(microphone.err(), Some(Problem::Missing));
    assert_eq!(speakers.err(), Some(Problem::Missing));
}
