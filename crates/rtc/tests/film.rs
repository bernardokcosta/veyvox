//! Reads films as people send them. Each of `films/` was made for this: two seconds with 25
//! pictures a second, 96 by 54, each one brighter than the one before, and a tone of 440 Hz.

#![expect(clippy::unwrap_used, reason = "a test may fail")]

use std::io::{self, Read as _, Seek as _, SeekFrom};

use veyvox_rtc::FilmFile;
use veyvox_video::{
    FileSource, FilmPart, FilmPicture, MemoryPicture, Picture as _, Size, Unplayable, Written,
    to_usual_colours,
};

const SIZE: Size = Size::new(96, 54);
const PICTURES: usize = 50;
const PICTURE_US: i64 = 40_000;
/// Some files count only milliseconds, and in some the sound begins a moment before.
const NEAR_US: i64 = 15_000;
/// How bright the first one is, and how much each one adds.
const DARKEST: f64 = 16.0;
const STEP: f64 = 4.0;

struct Bytes {
    file: io::Cursor<Vec<u8>>,
    has_length: bool,
}

impl FileSource for Bytes {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.file.read(buffer)
    }

    fn length(&self) -> Option<u64> {
        self.has_length.then_some(self.file.get_ref().len() as u64)
    }

    fn seek(&mut self, place: u64) {
        self.file.seek(SeekFrom::Start(place)).unwrap();
    }
}

fn bytes(name: &str) -> Vec<u8> {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/films");
    std::fs::read(format!("{folder}/{name}")).unwrap()
}

fn read(file: Vec<u8>) -> Result<FilmFile, Unplayable> {
    let file = Bytes {
        file: io::Cursor::new(file),
        has_length: true,
    };
    FilmFile::open(file, 2)
}

fn open(name: &str) -> FilmFile {
    read(bytes(name)).unwrap()
}

#[derive(Default)]
struct Seen {
    pictures: Vec<(i64, FilmPicture)>,
    /// When each piece of sound is, and how long.
    sounds: Vec<(i64, i64)>,
    loudest: f32,
}

fn rest(film: &mut FilmFile) -> Seen {
    let mut seen = Seen::default();
    loop {
        match film.read_on().unwrap() {
            FilmPart::Picture(at_us, picture) => seen.pictures.push((at_us, picture)),
            FilmPart::Sound {
                at_us,
                rate,
                channels,
                samples,
            } => {
                let frames = i64::try_from(samples.len() / channels).unwrap();
                seen.sounds
                    .push((at_us, frames * 1_000_000 / i64::from(rate)));
                seen.loudest = samples
                    .iter()
                    .fold(seen.loudest, |most, it| most.max(it.abs()));
            }
            FilmPart::Nothing => {}
            FilmPart::End => return seen,
        }
    }
}

/// Which one of the pictures it is, by how bright it is in the middle.
fn number_of(picture: &FilmPicture) -> usize {
    let copy = MemoryPicture::copy_of(&*picture.picture).unwrap();
    let planes = copy.planes().unwrap();
    let light = planes.y[planes.y_stride * 27 + 48];
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "it is small and not negative"
    )]
    let number = ((f64::from(light) - DARKEST) / STEP).round().max(0.0) as usize;
    number
}

#[track_caller]
fn assert_all_there(name: &str) {
    let seen = rest(&mut open(name));

    assert_eq!(seen.pictures.len(), PICTURES);
    for (number, (at_us, picture)) in seen.pictures.iter().enumerate() {
        assert_eq!(picture.picture.size(), SIZE);
        let expected = i64::try_from(number).unwrap() * PICTURE_US;
        assert!((at_us - expected).abs() <= NEAR_US, "{at_us} for {number}");
        assert!(number_of(picture).abs_diff(number) <= 1, "at {number}");
    }
}

#[track_caller]
fn assert_heard(name: &str) {
    let seen = rest(&mut open(name));

    let length: i64 = seen.sounds.iter().map(|(_, length)| length).sum();
    assert!((1_900_000..=2_100_000).contains(&length), "{length}");
    let (first, _) = seen.sounds[0];
    assert!((-50_000..=50_000).contains(&first), "{first}");
    assert!((0.05..=0.3).contains(&seen.loudest), "{}", seen.loudest);
}

#[test]
fn pictures_that_need_later_ones_come_in_their_order() {
    assert_all_there("h264.mp4");
    assert_heard("h264.mp4");
}

#[test]
fn films_as_browsers_make_them_are_read() {
    assert_all_there("vp9.webm");
    assert_heard("vp9.webm");
    assert_all_there("vp8.webm");
    assert_heard("vp8.webm");
}

#[test]
fn the_newest_codec_is_read() {
    assert_all_there("av1.mp4");
}

#[test]
fn a_song_has_no_pictures() {
    let film = open("song.mp3");
    let facts = film.facts();
    assert_eq!((facts.size, facts.has_sound), (None, true));
    assert_heard("song.mp3");
}

#[test]
fn a_film_says_what_it_is() {
    let facts = open("h264.mp4").facts();
    assert_eq!((facts.size, facts.has_sound), (Some(SIZE), true));
    let length = facts.length_us.unwrap();
    assert!((1_950_000..=2_100_000).contains(&length), "{length}");
}

#[test]
fn a_film_goes_on_from_another_place() {
    for name in ["h264.mp4", "vp9.webm", "vp8.webm", "av1.mp4"] {
        let mut film = open(name);
        film.read_on().unwrap();
        film.seek(1_300_000).unwrap();
        let seen = rest(&mut film);

        // At least every second there is a picture that needs no other.
        let (first, picture) = &seen.pictures[0];
        assert!((1_000_000 - NEAR_US..=1_300_000).contains(first), "{name}");
        let number = usize::try_from((first + PICTURE_US / 2) / PICTURE_US).unwrap();
        assert!(number_of(picture).abs_diff(number) <= 1, "{name}");
        assert_eq!(seen.pictures.len(), PICTURES - number, "{name}");

        // Also after its end.
        film.seek(0).unwrap();
        assert_eq!(rest(&mut film).pictures.len(), PICTURES, "{name}");
    }
}

#[test]
fn a_film_that_was_held_upright_is_shown_upright() {
    const PLAIN: [u32; 9] = [1 << 16, 0, 0, 0, 1 << 16, 0, 0, 0, 1 << 30];
    const TURNED: [u32; 9] = [0, 1 << 16, 0, 0xffff_0000, 0, 0, 0, 0, 1 << 30];
    let written = |matrix: [u32; 9]| matrix.map(u32::to_be_bytes).concat();
    let mut file = bytes("h264.mp4");
    let track = file.windows(4).position(|it| it == b"tkhd").unwrap();
    let place = file[track..]
        .windows(36)
        .position(|it| it == written(PLAIN))
        .unwrap();
    file[track + place..][..36].copy_from_slice(&written(TURNED));
    let mut turned = read(file).unwrap();

    let upright = Size::new(SIZE.height, SIZE.width);
    assert_eq!(turned.facts().size, Some(upright));
    let seen = rest(&mut turned);
    assert_eq!(seen.pictures[0].1.picture.size(), upright);
}

#[test]
fn colours_become_what_they_are_everywhere() {
    let seen = rest(&mut open("colours.mp4"));
    let (_, picture) = &seen.pictures[0];
    assert!(picture.is_full);
    assert_eq!(picture.written, Written::Bt709);

    let mut copy = MemoryPicture::copy_of(&*picture.picture).unwrap();
    let before = copy.planes().unwrap().y[0];
    to_usual_colours(
        &mut copy.planes_mut(),
        SIZE,
        picture.written,
        picture.is_full,
    );
    let planes = copy.planes().unwrap();
    let expected = 16.0 + f64::from(before) * 219.0 / 255.0;
    assert!((f64::from(planes.y[0]) - expected).abs() <= 1.0);
    assert!(planes.u[0].abs_diff(128) <= 1 && planes.v[0].abs_diff(128) <= 1);
}

#[test]
fn a_file_that_comes_once_is_read_as_well() {
    let stream = Bytes {
        file: io::Cursor::new(bytes("vp9.webm")),
        has_length: false,
    };
    let mut film = FilmFile::open(stream, 1).unwrap();
    assert_eq!(rest(&mut film).pictures.len(), PICTURES);
}

#[test]
fn what_only_few_can_read_is_refused() {
    assert!(read(bytes("hevc.mp4")).is_err());
    assert!(read(b"<html></html>".to_vec()).is_err());
    assert!(read(Vec::new()).is_err());
}

#[test]
fn a_broken_film_is_read_as_far_as_it_goes() {
    let whole = bytes("vp9.webm");
    let cut = whole[..whole.len() / 2].to_vec();
    let seen = rest(&mut read(cut).unwrap());
    assert!((5..PICTURES).contains(&seen.pictures.len()));

    // Whatever is wrong in it: it ends, and nothing else happens.
    for name in ["h264.mp4", "vp9.webm", "vp8.webm", "av1.mp4", "song.mp3"] {
        for start in (0..200).step_by(7) {
            let mut file = bytes(name);
            for byte in file.iter_mut().skip(start * 5).step_by(97) {
                *byte ^= 0x5a;
            }
            if let Ok(mut film) = read(file) {
                rest(&mut film);
            }
        }
    }
}
