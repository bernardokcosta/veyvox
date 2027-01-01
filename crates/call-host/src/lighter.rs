//! Makes films lighter before they are sent: their pictures are decoded, made smaller and
//! encoded again, by the graphics card if there is one that can. The sound is taken over as
//! it is.

use std::{
    collections::VecDeque,
    fs::File,
    io::{self, BufReader, BufWriter, Read as _, Seek as _, SeekFrom, Write as _},
    path::Path,
    sync::{
        Arc,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result, bail, ensure};
use veyvox_film::{Colours, Film, Plan, Turned, Units, Writer};
use veyvox_rtc::{Builtin, FilmFile};
use veyvox_video::{
    CodecError, Codecs, Encoded, Encoder, EncoderOutput, EncoderSetup, FileSource, FilmPart,
    FilmPicture, Part, Picture, Profile, Size, Stamp, Written,
};

use crate::usual::usual;

/// How long an encoder that has pictures may say nothing.
const PATIENCE: Duration = Duration::from_secs(3);
/// How long it gets for the last ones.
const LAST_WAIT: Duration = Duration::from_millis(500);
/// Whoever has more pictures than this waits for one before it gets the next. More than one can
/// only wait for an encoder that works on several.
const USUALLY_INSIDE: usize = 2;
const MOST_INSIDE: usize = 5;
/// How long to wait whether an encoder is one of those.
const A_MOMENT: Duration = Duration::from_millis(50);
/// The most pictures a second. Films that a phone took to be shown slowly have more.
const FASTEST: u32 = 60;
/// How often there is a picture from which somebody can go on who jumps to it.
const KEY_EVERY_US: i64 = 4_000_000;
/// The most threads that decode.
const MOST_THREADS: usize = 4;
/// So many of a hundred pictures may get lost.
const MOST_LOST: usize = 5;

/// Makes the film in the file `from` lighter and writes it to `to`, which has to be there. It
/// asks now and then whether it is over, and says how much of a hundred is done.
///
/// # Errors
///
/// If it stays as it is: it is light already, made in a way that is not known here, or nobody
/// waits for it any more. Then `to` is of no use.
pub fn lighter(
    from: &Path,
    to: &Path,
    is_over: &dyn Fn() -> bool,
    tell: &mut dyn FnMut(u8),
) -> Result<()> {
    let bytes = from.metadata()?.len();
    let film = Film::read(File::open(from)?)?;
    let times = || {
        let pieces = film.pictures.pieces.iter();
        pieces.map(|piece| film.pictures.at_us(piece))
    };
    let length_us = times().max().unwrap_or(0);
    let shown = times().filter(|at_us| *at_us >= 0).count();
    let first_us = if cfg!(target_os = "android") {
        // A phone also gives the pictures that are only there for those after them.
        times().min()
    } else {
        times().filter(|at_us| *at_us >= 0).min()
    };
    let size = open(from)?.facts().size.context("it has no pictures")?;
    let plan = Plan::new(bytes, (size.width, size.height), length_us);
    let plan = plan.context("it is light already")?;
    let rate = u64::try_from(length_us).unwrap_or(1).max(1);
    let rate = (shown as u64 * 1_000_000).div_ceil(rate);
    let job = Job {
        from,
        film: &film,
        bytes,
        plan,
        rate: u32::try_from(rate).unwrap_or(FASTEST).clamp(1, FASTEST),
        first_us: first_us.unwrap_or(0),
        length_us,
    };

    let codecs = veyvox_video::codecs();
    let hardware = of_hardware(&*codecs);
    let hardware = hardware.map(|(encoder, profile)| (encoder, profile, Colours::Said));
    let builtin = [Builtin::System, Builtin::Software];
    let builtin = builtin.map(|kind| (kind.encoder(), Profile::High, Colours::BT601));
    for (encoder, profile, colours) in hardware.chain(builtin) {
        let name = encoder.name();
        match job.run((encoder, profile), colours, to, is_over, tell) {
            Err(problem) if problem.is::<CodecError>() => {
                tracing::debug!(name, ?profile, %problem, "another encoder has to do it");
            }
            done => return done,
        }
    }
    bail!("nothing here encodes it")
}

/// The encoders of the graphics card or the phone, the best first. Many phones only have the
/// simplest one. What they make of H.265 is not for a file that everybody should play.
fn of_hardware(codecs: &dyn Codecs) -> impl Iterator<Item = (Box<dyn Encoder>, Profile)> {
    let profiles = codecs.encodes().into_iter();
    let profiles = profiles.filter(|profile| *profile != Profile::Hevc);
    profiles.filter_map(|profile| Some((codecs.encoder(profile)?, profile)))
}

fn open(file: &Path) -> Result<FilmFile> {
    let threads = thread::available_parallelism().map_or(1, |all| all.get() / 2);
    let threads = u32::try_from(threads.clamp(1, MOST_THREADS)).unwrap_or(1);
    let file = File::open(file)?;
    let length = file.metadata()?.len();
    Ok(FilmFile::open(
        Bytes {
            file: BufReader::new(file),
            length,
            place: Ok(()),
        },
        threads,
    )?)
}

/// A file on the disk.
struct Bytes {
    file: BufReader<File>,
    length: u64,
    /// How the last jump went.
    place: io::Result<()>,
}

impl FileSource for Bytes {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        std::mem::replace(&mut self.place, Ok(()))?;
        self.file.read(buffer)
    }

    fn length(&self) -> Option<u64> {
        Some(self.length)
    }

    fn seek(&mut self, place: u64) {
        self.place = self.file.seek(SeekFrom::Start(place)).map(drop);
    }
}

/// What has to be done.
struct Job<'a> {
    from: &'a Path,
    film: &'a Film,
    bytes: u64,
    plan: Plan,
    rate: u32,
    /// When the first picture is seen that a decoder gives.
    first_us: i64,
    length_us: i64,
}

impl Job<'_> {
    fn run(
        &self,
        (encoder, profile): (Box<dyn Encoder>, Profile),
        colours: Colours,
        to: &Path,
        is_over: &dyn Fn() -> bool,
        tell: &mut dyn FnMut(u8),
    ) -> Result<()> {
        let size = Size::new(self.plan.size.0, self.plan.size.1);
        let mut line = Line::open(
            encoder,
            &EncoderSetup {
                size,
                rate: self.rate,
                bitrate: self.plan.bitrate,
                is_screen: false,
                profile,
            },
        )?;
        let mut new = NewFilm::new(self, to)?;
        let mut file = open(self.from)?;
        let (mut given, mut last_us, mut key_us) = (0, None::<i64>, None::<i64>);
        let mut later_us = None;
        // Times are not exact: a picture may be a bit early.
        let shortest = 1_000_000 / i64::from(FASTEST) * 9 / 10;
        loop {
            ensure!(!is_over(), "nobody waits for it");
            let (at_us, picture) = match file.read_on()? {
                FilmPart::Picture(at_us, picture) => (at_us, picture),
                FilmPart::End => break,
                _ => continue,
            };
            let at_us = at_us + *later_us.get_or_insert(self.first_us - at_us);
            if at_us < 0 || last_us.is_some_and(|last_us| at_us < last_us + shortest) {
                continue;
            }
            ensure!(
                picture.written != Written::Bt2020,
                "its colours would not stay"
            );
            let is_key = key_us.is_none_or(|key_us| at_us >= key_us + KEY_EVERY_US);
            if is_key {
                key_us = Some(at_us);
            }
            last_us = Some(at_us);
            given += 1;

            line.make_room(&mut new)?;
            line.give(at_us, fitted(&picture, size), is_key)?;
            ensure!(
                Plan::is_worth_it(self.bytes, new.writer.length()),
                "it does not get lighter"
            );
            let percent = at_us.saturating_mul(100) / self.length_us.max(1);
            tell(u8::try_from(percent.clamp(0, 99)).unwrap_or(0));
        }
        line.finish(&mut new)?;
        if new.pictures * 100 < given * (100 - MOST_LOST) || given == 0 {
            return Err(CodecError::Failed("it lost too many pictures".to_owned()).into());
        }
        new.finish(self, colours, to)?;
        tell(100);
        Ok(())
    }
}

/// A picture as it is encoded.
fn fitted(picture: &FilmPicture, size: Size) -> Arc<dyn Picture> {
    let picture = usual(picture, size);
    let own = picture.size();
    if own == size {
        picture
    } else {
        picture.part(Part::all(own), size)
    }
}

/// What an encoder says.
enum Told {
    Encoded {
        number: u32,
        is_key: bool,
        bytes: Vec<u8>,
    },
    Dropped(u32),
}

struct Teller(Sender<Told>);

impl EncoderOutput for Teller {
    fn encoded(&self, picture: Encoded<'_>) {
        // Nobody listens once it is over.
        let _ = self.0.send(Told::Encoded {
            number: picture.stamp.rtp,
            is_key: picture.is_key,
            bytes: picture.bytes.to_vec(),
        });
    }

    fn dropped(&self, stamp: Stamp) {
        let _ = self.0.send(Told::Dropped(stamp.rtp));
    }
}

/// An encoder, and the pictures that are in it.
struct Line {
    encoder: Box<dyn Encoder>,
    told: Receiver<Told>,
    inside: VecDeque<(u32, i64)>,
    count: u32,
}

impl Line {
    fn open(mut encoder: Box<dyn Encoder>, setup: &EncoderSetup) -> Result<Self> {
        let (tell, told) = mpsc::channel();
        encoder.start(setup, Arc::new(Teller(tell)))?;
        Ok(Self {
            encoder,
            told,
            inside: VecDeque::new(),
            count: 0,
        })
    }

    fn give(&mut self, at_us: i64, picture: Arc<dyn Picture>, is_key: bool) -> Result<()> {
        self.count += 1;
        self.inside.push_back((self.count, at_us));
        let stamp = Stamp {
            rtp: self.count,
            render_ms: at_us / 1_000,
            ntp_ms: 0,
        };
        Ok(self.encoder.encode(picture, stamp, is_key)?)
    }

    /// Takes what is ready, and waits until there is room for one more: an encoder leaves out
    /// what comes too fast.
    fn make_room(&mut self, new: &mut NewFilm) -> Result<()> {
        while let Ok(told) = self.told.try_recv() {
            self.take(told, new)?;
        }
        while self.inside.len() >= USUALLY_INSIDE {
            let is_full = self.inside.len() >= MOST_INSIDE;
            let wait = if is_full { PATIENCE } else { A_MOMENT };
            match self.told.recv_timeout(wait) {
                Ok(told) => self.take(told, new)?,
                Err(RecvTimeoutError::Timeout) if !is_full => return Ok(()),
                Err(_) => {
                    let problem = "it gives nothing any more".to_owned();
                    return Err(CodecError::Failed(problem).into());
                }
            }
        }
        Ok(())
    }

    fn take(&mut self, told: Told, new: &mut NewFilm) -> Result<()> {
        let number = match told {
            Told::Encoded { number, .. } | Told::Dropped(number) => number,
        };
        let place = self.inside.iter().position(|(own, _)| *own == number);
        let Some((_, at_us)) = place.and_then(|place| self.inside.remove(place)) else {
            return Ok(());
        };
        if let Told::Encoded { is_key, bytes, .. } = told {
            // They come out as they went in: what was before this one is lost.
            self.inside.retain(|(own, _)| *own > number);
            new.add_picture(at_us, &bytes, is_key)?;
        }
        Ok(())
    }

    /// Waits for the last ones. An encoder may keep some that only another would bring out.
    fn finish(mut self, new: &mut NewFilm) -> Result<()> {
        let end = Instant::now() + LAST_WAIT;
        while !self.inside.is_empty() {
            let left = end.saturating_duration_since(Instant::now());
            let Ok(told) = self.told.recv_timeout(left) else {
                break;
            };
            self.take(told, new)?;
        }
        self.encoder.stop();
        Ok(())
    }
}

/// The film that is made.
struct NewFilm<'a> {
    film: &'a Film,
    source: BufReader<File>,
    /// How many pieces of the sound are in it.
    sounds: usize,
    pictures: usize,
    writer: Writer,
    units: Units,
    /// All pieces. What has to be before them in the file is only known at the end.
    pieces: BufWriter<File>,
}

impl<'a> NewFilm<'a> {
    fn new(job: &Job<'a>, to: &Path) -> Result<Self> {
        let folder = to.parent().context("a file is in a folder")?;
        Ok(Self {
            film: job.film,
            source: BufReader::new(File::open(job.from)?),
            sounds: 0,
            pictures: 0,
            // They are turned when they are decoded.
            writer: Writer::new(Turned::default(), job.film.sound.as_ref()),
            units: Units::default(),
            pieces: BufWriter::new(tempfile::tempfile_in(folder)?),
        })
    }

    fn add_picture(&mut self, at_us: i64, encoded: &[u8], is_key: bool) -> Result<()> {
        self.add_sound(at_us)?;
        let picture = self.units.filed(encoded)?;
        let length = u32::try_from(picture.len())?;
        self.writer.add_picture(at_us, length, is_key);
        self.pictures += 1;
        Ok(self.pieces.write_all(&picture)?)
    }

    /// Everything that is heard before this moment, so that a player finds both together.
    fn add_sound(&mut self, until_us: i64) -> Result<()> {
        let Some(track) = &self.film.sound else {
            return Ok(());
        };
        for piece in &track.pieces[self.sounds..] {
            if track.at_us(piece) > until_us {
                break;
            }
            let bytes = self.film.sound(piece, &mut self.source)?;
            self.writer.add_sound(piece);
            self.pieces.write_all(&bytes)?;
            self.sounds += 1;
        }
        Ok(())
    }

    fn finish(mut self, job: &Job, colours: Colours, to: &Path) -> Result<()> {
        self.add_sound(i64::MAX)?;
        let codec = self.units.codec(job.plan.size, colours)?;
        let head = self.writer.head(&codec)?;
        let length = head.len() as u64 + self.writer.length();
        ensure!(
            Plan::is_worth_it(job.bytes, length),
            "it does not get lighter"
        );
        let mut pieces = self
            .pieces
            .into_inner()
            .map_err(io::IntoInnerError::into_error)?;
        pieces.rewind()?;
        let mut to = File::create(to)?;
        to.write_all(&head)?;
        io::copy(&mut pieces, &mut to)?;
        Ok(())
    }
}

#[cfg(test)]
#[cfg(not(target_os = "android"))]
mod tests {
    use std::{cell::Cell, path::PathBuf};

    use rstest::rstest;
    use tempfile::TempDir;

    use super::*;

    const FILMS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../rtc/tests/films/");
    const HEAVY: usize = 9 * 1024 * 1024;

    /// A phone that only has the simplest of H.264.
    struct Simple;

    impl Codecs for Simple {
        fn encodes(&self) -> Vec<Profile> {
            vec![Profile::ConstrainedBaseline]
        }

        fn decodes(&self) -> Vec<Profile> {
            Vec::new()
        }

        fn encoder(&self, profile: Profile) -> Option<Box<dyn Encoder>> {
            (profile == Profile::ConstrainedBaseline).then(|| Builtin::Software.encoder())
        }

        fn decoder(&self, _: Profile) -> Option<Box<dyn veyvox_video::Decoder>> {
            None
        }
    }

    #[test]
    fn a_phone_that_only_has_the_simplest_encodes_with_that() {
        let profiles: Vec<_> = of_hardware(&Simple).map(|(_, profile)| profile).collect();
        assert_eq!(profiles, [Profile::ConstrainedBaseline]);
    }

    /// A film that is far too large for what is in it.
    fn heavy(name: &str) -> (TempDir, PathBuf, PathBuf) {
        let mut film = std::fs::read(format!("{FILMS}{name}")).unwrap();
        film.extend(u32::try_from(HEAVY).unwrap().to_be_bytes());
        film.extend(b"free");
        film.resize(film.len() + HEAVY - 8, 0);
        let folder = tempfile::tempdir().unwrap();
        let (from, to) = (folder.path().join("from"), folder.path().join("to"));
        std::fs::write(&from, film).unwrap();
        File::create(&to).unwrap();
        (folder, from, to)
    }

    fn make(from: &Path, to: &Path) -> Result<Vec<u8>> {
        let mut said = Vec::new();
        lighter(from, to, &|| false, &mut |percent| said.push(percent))?;
        Ok(said)
    }

    /// When each picture is seen, and how bright it is.
    fn pictures(file: &Path) -> Vec<(i64, u32)> {
        let mut file = open(file).unwrap();
        let mut all = Vec::new();
        loop {
            match file.read_on().unwrap() {
                FilmPart::Picture(at_us, picture) => {
                    let size = picture.picture.size();
                    let usual = veyvox_video::MemoryPicture::copy_of(&*usual(&picture, size));
                    let usual = usual.unwrap();
                    let light = usual.planes().unwrap().y;
                    let sum: u32 = light.iter().copied().map(u32::from).sum();
                    all.push((at_us, sum / u32::try_from(light.len()).unwrap()));
                }
                FilmPart::End => return all,
                _ => {}
            }
        }
    }

    #[rstest]
    #[case::h264("h264.mp4")]
    #[case::av1("av1.mp4")]
    fn a_lighter_film_shows_and_says_the_same(#[case] name: &str) {
        let (_folder, from, to) = heavy(name);
        let said = make(&from, &to).unwrap();

        assert!(said.is_sorted());
        assert_eq!(said.last(), Some(&100));
        let (old, new) = (pictures(&from), pictures(&to));
        assert_eq!(old.len(), new.len());
        for ((old_us, old_light), (new_us, new_light)) in old.into_iter().zip(new) {
            assert!((old_us - new_us).abs() <= 1_000, "{old_us} {new_us}");
            assert!(
                old_light.abs_diff(new_light) <= 3,
                "{old_light} {new_light}"
            );
        }
        let [old, new] = [from, to].map(|file| Film::read(File::open(file).unwrap()).unwrap());
        assert_eq!(new.sound.is_some(), old.sound.is_some());
        for (new, old) in new.sound.iter().zip(&old.sound) {
            let of = |track: &veyvox_film::Track| {
                let pieces = track.pieces.iter();
                pieces.map(|it| (it.at, it.length)).collect::<Vec<_>>()
            };
            assert_eq!(of(new), of(old));
        }
    }

    #[test]
    fn a_film_nobody_waits_for_is_not_made() {
        let (_folder, from, to) = heavy("h264.mp4");
        let asked = Cell::new(0);
        let is_over = || {
            asked.set(asked.get() + 1);
            asked.get() > 3
        };
        assert!(lighter(&from, &to, &is_over, &mut |_| {}).is_err());
        assert_eq!(asked.get(), 4);
    }

    #[test]
    fn what_is_light_or_no_film_stays_as_it_is() {
        let folder = tempfile::tempdir().unwrap();
        let to = folder.path().join("to");
        let light = PathBuf::from(format!("{FILMS}h264.mp4"));
        assert!(make(&light, &to).is_err());
        let (_folder, unknown, _) = heavy("hevc.mp4");
        assert!(make(&unknown, &to).is_err(), "nobody can decode it");
        let song = PathBuf::from(format!("{FILMS}song.mp3"));
        assert!(make(&song, &to).is_err());
        assert!(!to.exists());
    }
}
