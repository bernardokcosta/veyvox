//! Films as programs write them, read and written again.

#![expect(clippy::unwrap_used, reason = "a test may fail")]

use std::{fs, io::Cursor, path::Path};

use rstest::rstest;
use veyvox_film::{Codec, Film, Problem, Writer};

fn bytes(name: &str) -> Vec<u8> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"));
    let own = folder.join("tests/films").join(name);
    let of_calls = folder.join("../rtc/tests/films").join(name);
    fs::read(own).or_else(|_| fs::read(of_calls)).unwrap()
}

fn film(name: &str) -> (Vec<u8>, Film) {
    let bytes = bytes(name);
    let film = Film::read(Cursor::new(&bytes)).unwrap();
    (bytes, film)
}

/// Everything of a film, put into a new file as it is.
fn copied(bytes: &[u8], film: &Film, codec: &Codec) -> Vec<u8> {
    let mut source = Cursor::new(bytes);
    let mut writer = Writer::new(film.turned.clone(), film.sound.as_ref());
    let mut data = Vec::new();
    let sounds = film.sound.iter().flat_map(|track| {
        let own = track.pieces.iter();
        own.map(|piece| (track.at_us(piece), piece))
    });
    let mut sounds = sounds.peekable();
    for picture in &film.pictures.pieces {
        let at_us = film.pictures.at_us(picture);
        while let Some((_, sound)) = sounds.next_if(|(sound_us, _)| *sound_us <= at_us) {
            writer.add_sound(sound);
            data.extend(film.sound(sound, &mut source).unwrap());
        }
        let start = usize::try_from(picture.place).unwrap();
        writer.add_picture(at_us, picture.length, picture.is_key);
        data.extend(&bytes[start..start + picture.length as usize]);
    }
    for (_, sound) in sounds {
        writer.add_sound(sound);
        data.extend(film.sound(sound, &mut source).unwrap());
    }
    let mut whole = writer.head(codec).unwrap();
    assert_eq!(writer.length(), data.len() as u64);
    whole.extend(data);
    whole
}

#[rstest]
#[case("h264.mp4")]
#[case("hevc.mp4")]
#[case("av1.mp4")]
fn a_film_that_is_written_again_is_the_same(#[case] name: &str) {
    let (source, mut first) = film(name);
    // An encoder that is in a hurry gives them in the order in which they are seen.
    first.pictures.pieces.sort_by_key(|piece| piece.at);
    let copy = copied(&source, &first, &first.pictures.codec);
    let second = Film::read(Cursor::new(&copy)).unwrap();

    assert_eq!(second.turned, first.turned);
    let tracks = [(&first.pictures, &second.pictures)].into_iter();
    for (old, new) in tracks.chain(first.sound.as_ref().zip(second.sound.as_ref())) {
        assert_eq!(new.codec, old.codec);
        assert_eq!(new.pieces.len(), old.pieces.len());
        for (new_piece, old_piece) in new.pieces.iter().zip(&old.pieces) {
            assert!((new.at_us(new_piece) - old.at_us(old_piece)).abs() <= 12);
            assert_eq!(new_piece.is_key, old_piece.is_key);
            let of = |bytes: &[u8], piece: &veyvox_film::Piece| {
                let start = usize::try_from(piece.place).unwrap();
                bytes[start..start + piece.length as usize].to_vec()
            };
            assert!(of(&copy, new_piece) == of(&source, old_piece));
        }
    }
    assert_eq!(second.sound.is_some(), first.sound.is_some());
}

#[test]
fn a_file_that_is_cut_off_or_no_film_is_a_problem() {
    let whole = bytes("h264.mp4");
    for bytes in [
        &whole[..whole.len() / 2],
        &whole[..20],
        b"what somebody wrote",
        b"",
    ] {
        // The index may be at the beginning.
        if let Ok(film) = Film::read(Cursor::new(bytes)) {
            let last = film.pictures.pieces.last().unwrap();
            assert!(last.place + u64::from(last.length) > bytes.len() as u64);
        }
    }
    let song = Film::read(Cursor::new(bytes("song.mp3")));
    assert!(matches!(song, Err(Problem::Unknown(_))));
}

#[test]
fn a_broken_index_never_does_harm() {
    let whole = bytes("h264.mp4");
    let index = whole.windows(4).position(|it| it == b"moov").unwrap();
    let mut state = 7_u32;
    for _ in 0..3_000 {
        let mut broken = whole.clone();
        for _ in 0..3 {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let place = index + 8 + state as usize % 1_500;
            if let Some(byte) = broken.get_mut(place) {
                *byte = state.to_be_bytes()[1];
            }
        }
        let _ = Film::read(Cursor::new(&broken));
    }
}

#[test]
fn matroska_and_quicktime_say_the_same_of_the_same_film() {
    let (mkv, first) = film("aac.mkv");
    let (mov, second) = film("turned.mov");

    let mut times = [&first, &second].map(|film| {
        let pieces = film.pictures.pieces.iter();
        let mut times: Vec<_> = pieces.map(|piece| film.pictures.at_us(piece)).collect();
        times.sort_unstable();
        times
    });
    let [first_times, second_times] = &mut times;
    assert_eq!(first_times.len(), second_times.len());
    for (one, other) in first_times.iter().zip(second_times) {
        // Matroska only knows milliseconds.
        assert!((one - *other).abs() <= 1_000, "{one} {other}");
    }

    let sounds = [&first, &second].map(|film| film.sound.as_ref().unwrap());
    let all = sounds.map(|sound| sound.pieces.len());
    assert!(all[0].abs_diff(all[1]) <= 1, "{all:?}");
    for (one, other) in sounds[0].pieces.iter().zip(&sounds[1].pieces) {
        let far = sounds[0].at_us(one) - sounds[1].at_us(other);
        assert!(far.abs() <= 1_000, "{far}");
        let one = first.sound(one, &mut Cursor::new(&mkv)).unwrap();
        assert!(one == second.sound(other, &mut Cursor::new(&mov)).unwrap());
    }
    assert_ne!(second.turned, first.turned);
}

#[test]
fn a_film_in_fragments_is_left_as_it_is() {
    let film = Film::read(Cursor::new(bytes("fragments.mp4")));
    assert!(matches!(film, Err(Problem::Unknown(_))), "{film:?}");
}

#[rstest]
#[case("h264.mp4", "avc1.")]
#[case("hevc.mp4", "hev1.1.")]
#[case("av1.mp4", "av01.0.")]
fn a_browser_is_told_what_it_decodes(#[case] name: &str, #[case] codec: &str) {
    let (bytes, film) = film(name);
    let config = film.pictures.config().unwrap();
    assert!(config.codec.starts_with(codec), "{}", config.codec);
    assert_eq!(config.size, (96, 54));
    // It is in the file just so.
    let own = &config.description[..];
    assert!(bytes.windows(own.len()).any(|part| part == own));
}
