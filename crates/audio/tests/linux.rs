//! What a sound server does with streams, devices and programs.
//!
//! These play tones and change devices, so they are only for a server without speakers:
//!
//! ```sh
//! pulseaudio -n --daemonize --exit-idle-time=-1 -L module-native-protocol-unix
//! cargo test -p veyvox-audio --test linux -- --ignored --test-threads 1
//! ```
//!
//! They pass with `PipeWire` as well, but for the microphone: the one that `PipeWire` 0.3.48 makes
//! for this gives nothing to anybody, `parec` included.
#![cfg(target_os = "linux")]
#![expect(clippy::unwrap_used, reason = "a test that cannot go on has failed")]

use std::{
    f32::consts::TAU,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
        mpsc::{Receiver, channel},
    },
    thread::sleep,
    time::Duration,
};

use veyvox_audio::{
    Loopback, Microphone, Problem, ProcessId, Purpose, Speakers,
    devices::{Devices, Watcher},
};
use veyvox_voice::Meter;

const PATIENCE: Duration = Duration::from_secs(5);

/// A device of the server that is there until this is dropped.
struct Fake {
    module: String,
}

impl Fake {
    /// Speakers whose sound goes nowhere.
    fn speakers(name: &str) -> Self {
        // Without this it is up to two seconds late when it starts, as no real device is.
        let quick = "norewinds=1";
        Self::load(&["module-null-sink", &format!("sink_name={name}"), quick])
    }

    /// A microphone that hears what other speakers play.
    fn microphone(name: &str, of: &str) -> Self {
        Self::load(&[
            "module-remap-source",
            &format!("source_name={name}"),
            &format!("master={of}.monitor"),
        ])
    }

    fn load(arguments: &[&str]) -> Self {
        // Only the first test can say where it goes.
        let _ = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::DEBUG)
            .with_test_writer()
            .try_init();
        let module = pactl(&[&["load-module"], arguments].concat());
        Self { module }
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        pactl(&["unload-module", &self.module]);
    }
}

fn pactl(arguments: &[&str]) -> String {
    let output = Command::new("pactl").args(arguments).output().unwrap();
    assert!(output.status.success(), "pactl {arguments:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// Plays a tone, not loud. How often it was asked for a piece is counted.
fn tone(device: Option<&str>) -> (Speakers, Arc<AtomicU32>, Receiver<Problem>) {
    let (tell, ended) = channel();
    let asked = Arc::new(AtomicU32::new(0));
    let counter = Arc::clone(&asked);
    let mut turn = 0.0_f32;
    let speakers = Speakers::open(
        device,
        Purpose::Call,
        move |piece, _| {
            counter.fetch_add(1, Ordering::Relaxed);
            for frame in piece.as_chunks_mut::<2>().0 {
                *frame = [0.1 * turn.sin(); 2];
                turn = (turn + TAU * 440.0 / 48_000.0) % TAU;
            }
        },
        move |problem| tell.send(problem).unwrap(),
    )
    .unwrap();
    (speakers, asked, ended)
}

/// How loud it was after a second, in dBFS.
fn loudness(without: ProcessId) -> f32 {
    let (tell, told) = channel();
    let mut meter = Meter::new();
    let _loopback = Loopback::open(
        without,
        move |piece| {
            meter.hear(piece.iter().copied());
            let _ = tell.send(meter.level());
        },
        |_| {},
    )
    .unwrap();
    sleep(Duration::from_secs(1));
    told.try_iter().last().unwrap()
}

#[test]
#[ignore = "plays a tone"]
fn a_computer_is_heard_without_one_program() {
    let _speakers = Fake::speakers("first");
    let (_tone, ..) = tone(Some("first"));

    let everything = loudness(ProcessId(u32::MAX));
    assert!((everything + 23.0).abs() < 0.5, "{everything} dBFS");
    assert!(loudness(ProcessId::own()) < -90.0);
}

#[test]
#[ignore = "plays a tone"]
fn a_program_that_changes_its_device_is_still_heard() {
    let _first = Fake::speakers("first");
    let (_tone, ..) = tone(None);
    let (tell, told) = channel();
    let mut meter = Meter::new();
    let _loopback = Loopback::open(
        ProcessId(u32::MAX),
        move |piece| {
            meter.hear(piece.iter().copied());
            let _ = tell.send(meter.level());
        },
        |_| {},
    )
    .unwrap();
    sleep(Duration::from_secs(1));
    let _second = Fake::speakers("second");
    pactl(&["set-default-sink", "second"]);
    sleep(Duration::from_secs(1));

    let last = told.try_iter().last().unwrap();
    assert!((last + 23.0).abs() < 0.5, "{last} dBFS");
}

#[test]
#[ignore = "plays a tone"]
fn a_microphone_hears_with_all_its_channels() {
    let _speakers = Fake::speakers("first");
    let _source = Fake::microphone("hears", "first");
    let (_tone, ..) = tone(Some("first"));
    let (tell, told) = channel();
    let mut meter = Meter::new();
    let _microphone = Microphone::open(
        Some("hears"),
        move |piece, heard| {
            meter.hear(piece.iter().copied());
            let _ = tell.send((meter.level(), heard.latency));
        },
        |_| {},
    )
    .unwrap();
    sleep(Duration::from_secs(1));

    let (level, latency) = told.try_iter().last().unwrap();
    assert!((level + 23.0).abs() < 0.5, "{level} dBFS");
    assert!(latency < Duration::from_millis(100), "{latency:?}");
}

#[test]
#[ignore = "changes the devices"]
fn a_device_that_goes_ends_with_missing() {
    let speakers = Fake::speakers("first");
    let _other = Fake::speakers("second");
    let (_tone, _, ended) = tone(Some("first"));
    drop(speakers);

    assert_eq!(ended.recv_timeout(PATIENCE), Ok(Problem::Missing));
}

#[test]
#[ignore = "changes the devices"]
fn the_default_is_followed_when_it_changes_and_when_it_goes() {
    let _first = Fake::speakers("first");
    let second = Fake::speakers("second");
    pactl(&["set-default-sink", "first"]);
    let (_tone, asked, ended) = tone(None);
    let plays_on_default = || {
        let device = pactl(&["get-default-sink"]);
        sleep(Duration::from_secs(1));
        let before = asked.load(Ordering::Relaxed);
        sleep(Duration::from_millis(500));
        let pieces = asked.load(Ordering::Relaxed) - before;
        assert!((45..=60).contains(&pieces), "{pieces} pieces");

        let index = pactl(&["list", "short", "sinks"])
            .lines()
            .find(|line| line.split('\t').nth(1) == Some(&*device))
            .and_then(|line| line.split('\t').next())
            .unwrap()
            .to_owned();
        let inputs = pactl(&["list", "short", "sink-inputs"]);
        assert_eq!(inputs.lines().count(), 1, "{inputs}");
        assert_eq!(inputs.split('\t').nth(1), Some(&*index), "{device}");
    };
    plays_on_default();

    pactl(&["set-default-sink", "second"]);
    plays_on_default();

    drop(second);
    plays_on_default();
    assert!(ended.try_recv().is_err());
}

#[test]
#[ignore = "changes the devices"]
fn a_watcher_tells_of_new_devices_and_another_default() {
    let _first = Fake::speakers("first");
    pactl(&["set-default-sink", "first"]);
    let (tell, told) = channel();
    let _watcher = Watcher::new(move |devices: &Devices| {
        let _ = tell.send(devices.clone());
    })
    .unwrap();
    sleep(Duration::from_millis(500));

    let _second = Fake::speakers("second");
    let devices = told.recv_timeout(PATIENCE).unwrap();
    assert!(devices.speakers.iter().any(|device| device.id == "second"));
    // What speakers play is no microphone.
    assert!(devices.microphones.is_empty(), "{devices:?}");

    pactl(&["set-default-sink", "second"]);
    let is_default = |devices: Devices| {
        let mut speakers = devices.speakers.iter();
        speakers.any(|device| device.id == "second" && device.is_default)
    };
    assert!(is_default(told.recv_timeout(PATIENCE).unwrap()));
}
