//! The screens of this computer. Nothing of what is on them is kept or printed.
//!
//! `cargo test -p veyvox-video --test screen -- --ignored --nocapture`

#![expect(clippy::unwrap_used, reason = "tests")]

use std::{
    sync::{Arc, mpsc::channel},
    time::{Duration, Instant},
};

use rstest::rstest;
use veyvox_video::{
    MemoryPicture, Part, Picture, Plan, Problem, Screen, ScreenSetup, Size, SourceKind, sources,
};

const LONG: Duration = Duration::from_secs(5);
const MOST: Size = Size::new(1280, 720);

fn setup(source: String, is_sdr: bool) -> ScreenSetup {
    ScreenSetup {
        source: Some(source),
        plan: Plan {
            most: Some(MOST),
            rate: 30,
        },
        is_sdr,
    }
}

#[test]
#[ignore = "needs a screen"]
fn screens_come_first_and_have_something_on_them() {
    let start = Instant::now();
    let found = sources().unwrap();
    let screens = found
        .iter()
        .take_while(|one| one.kind == SourceKind::Screen)
        .count();
    let rest = &found[screens..];
    println!(
        "{screens} screens and {} windows in {:?}, {} with a picture, {} with an icon",
        rest.len(),
        start.elapsed(),
        rest.iter().filter(|one| one.thumbnail.is_some()).count(),
        rest.iter().filter(|one| one.icon.is_some()).count(),
    );

    assert!(screens > 0);
    assert!(rest.iter().all(|one| one.kind == SourceKind::Window));
    assert!(rest.iter().all(|one| !one.name.is_empty()));
    for thumbnail in found.iter().filter_map(|one| one.thumbnail.as_ref()) {
        let Size { width, height } = thumbnail.size;
        assert_eq!(thumbnail.rgba.len(), (width * height * 4) as usize);
        assert!(width <= 320 && height <= 180);
    }
}

/// How bright a picture is, in rough parts.
fn light(picture: Arc<dyn Picture>, size: Size) -> Vec<u8> {
    let whole = Part::all(picture.size());
    let small = MemoryPicture::copy_of(&*picture.part(whole, size)).unwrap();
    small.planes().unwrap().y.to_vec()
}

#[rstest]
#[case::as_it_is(false)]
#[case::in_the_usual_range(true)]
#[ignore = "needs a screen"]
fn what_is_captured_is_what_is_on_the_screen(#[case] is_sdr: bool) {
    let source = sources().unwrap().swap_remove(0);
    let (tell, pictures) = channel();
    let start = Instant::now();
    let screen = Screen::open(
        setup(source.id, is_sdr),
        move |picture, _| tell.send((picture, Instant::now())).unwrap(),
        |problem| panic!("{problem}"),
    )
    .unwrap();
    println!("the first picture after {:?}", start.elapsed());

    let (first, _) = pictures.recv_timeout(LONG).unwrap();
    let size = first.size();
    assert!(size.width == MOST.width || size.height == MOST.height);
    let thumbnail = source.thumbnail.unwrap();
    let captured = light(first, thumbnail.size);
    let pixels = thumbnail.rgba.as_chunks::<4>().0.iter();
    let away: f64 = pixels
        .zip(&captured)
        .map(|(pixel, captured)| {
            let [red, green, blue] = [0, 1, 2].map(|index| f64::from(pixel[index]));
            let light = 16.0 + 0.257 * red + 0.504 * green + 0.098 * blue;
            (light - f64::from(*captured)).abs()
        })
        .sum::<f64>()
        / f64::from(u32::try_from(captured.len()).unwrap());
    println!("{away:.1} away from what is on the screen");
    assert!(
        away < 12.0,
        "something moves a lot, or the colours are wrong"
    );

    std::thread::sleep(Duration::from_secs(2));
    let count = pictures.try_iter().count();
    println!("{count} more in 2 seconds");
    assert!((2..=62).contains(&count));

    screen.set(Plan {
        most: Some(Size::new(640, 360)),
        rate: 30,
    });
    let until = Instant::now() + LONG;
    while pictures.recv_timeout(LONG).unwrap().0.size().width > 640 {
        assert!(Instant::now() < until, "it does not become smaller");
    }
}

#[test]
#[ignore = "needs a screen"]
fn what_is_not_there_cannot_be_captured() {
    let setup = setup("window:1".into(), false);
    let screen = Screen::open(setup, |_, _| {}, |_| {});

    assert_eq!(screen.err(), Some(Problem::Missing));
}
