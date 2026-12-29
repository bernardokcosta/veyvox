//! One film that is open. A thread reads it ahead, and another shows its pictures and keeps
//! its speakers.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result};
use parking_lot::{Condvar, Mutex};
use reqwest::Client;
use tokio::runtime::Handle;
use veyvox_audio::{Purpose, Speakers};
use veyvox_call::{
    engine::Place,
    player::{FilmCanvas, FilmFacts, FilmId, FilmMoment, FilmState, PlayerNews},
};
use veyvox_rtc::FilmFile;
use veyvox_video::{
    FilmPart, FilmPicture, MemoryPicture, Part, Picture, Show, Size, Way, Written, scale,
    to_usual_colours,
};

use super::{
    feeder::Feeder,
    reel::{Reel, Weighty},
    source::Download,
};
use crate::news::News;

/// How often it is said where a film is while it plays.
const SAID_EVERY: Duration = Duration::from_millis(200);
/// How long speakers stay open after a film stopped. To open them takes a moment.
const LINGER: Duration = Duration::from_secs(5);
/// How long to wait before speakers are tried again.
const RETRY: Duration = Duration::from_secs(2);
/// If pictures are so far ahead of the sound, there is no sound in between.
const NO_SOUND_US: i64 = 2_000_000;
/// How long the last picture is seen at most, whatever a file says about its length.
const LAST_PICTURE_US: i64 = 1_000_000;
/// The most threads that decode the pictures of one film.
const MOST_THREADS: usize = 4;
/// The slowest and the fastest that a film can be played, in percent.
const SPEEDS: (u16, u16) = (25, 400);

impl Weighty for FilmPicture {
    fn bytes(&self) -> usize {
        let size = self.picture.size();
        size.width as usize * size.height as usize * 3 / 2
    }
}

struct State {
    reel: Reel<FilmPicture>,
    canvas: Option<FilmCanvas>,
    is_over: bool,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    download: Download,
    /// Whether its speakers are there and still play.
    has_speakers: AtomicBool,
}

impl Shared {
    fn change(&self, change: impl FnOnce(&mut State)) {
        change(&mut self.state.lock());
        self.changed.notify_all();
    }
}

/// A film. Dropping it ends it, and nobody waits for that.
pub(super) struct Film(Arc<Shared>);

impl Film {
    /// Opens the file at an address. What comes of it is said to `news`.
    pub(super) fn open(
        id: FilmId,
        (client, address): (Client, String),
        runtime: &Handle,
        news: &News<PlayerNews>,
    ) -> Result<Self> {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                reel: Reel::new(),
                canvas: None,
                is_over: false,
            }),
            changed: Condvar::new(),
            download: Download::start(runtime, client, address),
            has_speakers: AtomicBool::new(false),
        });
        let (own, news) = (Arc::clone(&shared), news.clone());
        thread::Builder::new()
            .name("film".to_owned())
            .spawn(move || {
                if let Err(problem) = read(id, &own, &news) {
                    tracing::info!(%problem, "a film cannot be played");
                    if !own.state.lock().is_over {
                        news.tell(PlayerNews::Failed(id));
                    }
                    own.change(|state| state.is_over = true);
                }
            })
            .context("no thread for a film")?;
        Ok(Self(shared))
    }

    pub(super) fn play(&self) {
        self.0.download.play();
        self.0.change(|state| {
            if state.reel.state() == FilmState::Over {
                // Once more from the beginning.
                state.reel.jump(0);
            }
            state.reel.play();
        });
    }

    pub(super) fn pause(&self) {
        self.0.change(|state| state.reel.pause(Instant::now()));
    }

    pub(super) fn seek(&self, at_ms: u64) {
        let place = i64::try_from(at_ms.saturating_mul(1_000)).unwrap_or(i64::MAX);
        self.0.change(|state| state.reel.jump(place));
    }

    pub(super) fn set_volume(&self, percent: u16) {
        self.0.change(|state| state.reel.set_volume(percent));
    }

    pub(super) fn set_speed(&self, percent: u16) {
        let percent = percent.clamp(SPEEDS.0, SPEEDS.1);
        self.0
            .change(|state| state.reel.set_speed(percent, Instant::now()));
    }

    pub(super) fn draw(&self, canvas: Option<FilmCanvas>) {
        self.0.change(|state| state.canvas = canvas);
    }
}

impl Drop for Film {
    fn drop(&mut self) {
        self.0.change(|state| state.is_over = true);
    }
}

/// Reads a film until it is closed. This is the thread that everything broken in a file is
/// met on.
fn read(id: FilmId, shared: &Arc<Shared>, news: &News<PlayerNews>) -> Result<()> {
    let threads = thread::available_parallelism().map_or(1, |all| all.get() / 2);
    let threads = u32::try_from(threads.clamp(1, MOST_THREADS)).unwrap_or(1);
    let mut file = FilmFile::open(shared.download.reader(), threads)?;
    let facts = file.facts();
    news.tell(PlayerNews::Opened(
        id,
        FilmFacts {
            length_ms: facts.length_us.map(|length| length / 1_000),
            size: facts.size.map(|size| (size.width, size.height)),
            has_sound: facts.has_sound,
        },
    ));
    shared.change(|state| state.reel.know(facts.has_sound, facts.size.is_some()));

    let (own, news) = (Arc::clone(shared), news.clone());
    thread::Builder::new()
        .name("film's pictures".to_owned())
        .spawn(move || Presenter::new(id, own, news, facts.length_us).run())
        .context("no thread for pictures")?;

    let length_us = facts.length_us.and_then(|it| i64::try_from(it).ok());
    let mut round = 0;
    let mut last_us = 0;
    let mut feeder = Feeder::new(0, 100);
    loop {
        let mut state = shared.state.lock();
        while !state.is_over && state.reel.round() == round && !state.reel.needs_more() {
            shared.changed.wait(&mut state);
        }
        if state.is_over {
            return Ok(());
        }
        let place = state.reel.start_us();
        let is_elsewhere = state.reel.round() != round;
        if is_elsewhere {
            round = state.reel.round();
            feeder = Feeder::new(place, state.reel.percent());
            last_us = place;
        }
        drop(state);

        if is_elsewhere && let Err(problem) = file.seek(place) {
            // It goes on where it was, which is better than nothing.
            tracing::debug!(%problem, "a place in a film is not found");
        }
        let (mut pictures, mut sounds, mut is_end) = (Vec::new(), Vec::new(), false);
        match file.read_on()? {
            FilmPart::Picture(at_us, picture) => {
                last_us = last_us.max(at_us);
                pictures.extend(feeder.picture(at_us, picture));
                if facts.has_sound && at_us - feeder.heard_us() > NO_SOUND_US {
                    sounds.extend(feeder.silence_until(at_us));
                }
            }
            FilmPart::Sound {
                at_us,
                rate,
                channels,
                samples,
            } => sounds = feeder.sound(at_us, rate, channels, &samples),
            FilmPart::Nothing => continue,
            FilmPart::End => {
                anyhow::ensure!(!shared.download.has_failed(), "the rest does not arrive");
                pictures.extend(feeder.end());
                is_end = true;
            }
        }
        shared.change(|state| {
            // While this was read somebody may have gone elsewhere.
            if state.reel.round() != round {
                return;
            }
            for (at_us, picture) in pictures {
                state.reel.add_picture(at_us, picture);
            }
            for (at_us, sound) in sounds {
                state.reel.add_sound(at_us, sound);
            }
            if is_end {
                let known = last_us.max(feeder.heard_us());
                let end = length_us.unwrap_or(known);
                state.reel.end(end.clamp(known, known + LAST_PICTURE_US));
            }
        });
    }
}

/// Shows pictures when their time has come, keeps speakers, and says where the film is.
struct Presenter {
    id: FilmId,
    shared: Arc<Shared>,
    news: News<PlayerNews>,
    length_us: Option<u64>,
    speakers: Option<Speakers>,
    /// When speakers may be closed or tried again.
    speakers_until: Option<Instant>,
    shown: Shown,
    said: Option<(FilmMoment, Instant)>,
}

/// What the window has of a film.
#[derive(Default)]
struct Shown {
    canvas: Option<FilmCanvas>,
    show: Option<Show>,
    is_placed: bool,
    /// Kept: a film that stands still brings no other.
    last: Option<FilmPicture>,
}

impl Presenter {
    fn new(
        id: FilmId,
        shared: Arc<Shared>,
        news: News<PlayerNews>,
        length_us: Option<u64>,
    ) -> Self {
        Self {
            id,
            shared,
            news,
            length_us,
            speakers: None,
            speakers_until: None,
            shown: Shown::default(),
            said: None,
        }
    }

    fn run(mut self) {
        loop {
            let has_asked = self.keep_speakers();
            let shared = Arc::clone(&self.shared);
            let mut state = shared.state.lock();
            if state.is_over {
                return;
            }
            if state.reel.wants_speakers() != has_asked {
                continue;
            }
            let now = Instant::now();
            state.reel.go_on(now);
            let picture = state.reel.due(now);
            let canvas = state.canvas;
            let mut moment = FilmMoment {
                state: state.reel.state(),
                at_ms: to_ms(state.reel.position(now)),
                loaded_ms: 0,
            };
            drop(state);
            // What was read may leave room for more.
            self.shared.changed.notify_all();

            self.show(picture, canvas);
            moment.loaded_ms = self.loaded_ms(moment.at_ms);
            self.say(moment, now);

            let mut state = shared.state.lock();
            let now = Instant::now();
            let is_waited_for = state.reel.state() == FilmState::Waiting && state.reel.is_ready();
            if state.is_over || state.reel.has_due(now) || is_waited_for {
                continue;
            }
            let wait = state
                .reel
                .until_next(now)
                .unwrap_or(SAID_EVERY)
                .min(SAID_EVERY);
            self.shared.changed.wait_for(&mut state, wait);
        }
    }

    /// Opens speakers when they are needed. This can take a moment, in which time stands
    /// still. Whether they were needed.
    fn keep_speakers(&mut self) -> bool {
        let now = Instant::now();
        let is_wanted = self.shared.state.lock().reel.wants_speakers();
        if self.speakers.is_some() && !self.shared.has_speakers.load(Ordering::Relaxed) {
            // The device is gone. There is another one now, or none.
            self.speakers = None;
        }
        let is_time = self.speakers_until.is_none_or(|until| now >= until);
        if is_wanted {
            if self.speakers.is_some() {
                self.speakers_until = None;
            } else if is_time {
                self.open_speakers();
                self.speakers_until = self.speakers.is_none().then(|| now + RETRY);
            }
        } else if self.speakers.is_some() {
            let until = *self.speakers_until.get_or_insert(now + LINGER);
            if now >= until {
                self.speakers = None;
                self.speakers_until = None;
            }
        }
        let is_heard = self.speakers.is_some();
        let mut state = self.shared.state.lock();
        state.reel.set_heard(is_heard, Instant::now());
        is_wanted
    }

    fn open_speakers(&mut self) {
        self.shared.has_speakers.store(true, Ordering::Relaxed);
        let (own, gone) = (Arc::clone(&self.shared), Arc::clone(&self.shared));
        let opened = Speakers::open(
            None,
            Purpose::Film,
            move |piece, played| {
                let mut state = own.state.lock();
                state.reel.fill(piece, played.latency, Instant::now());
                let needs_more = state.reel.needs_more();
                drop(state);
                if needs_more {
                    own.changed.notify_all();
                }
            },
            move |problem| {
                tracing::info!(%problem, "the speakers are gone");
                gone.has_speakers.store(false, Ordering::Relaxed);
                gone.changed.notify_all();
            },
        );
        match opened {
            Ok(speakers) => self.speakers = Some(speakers),
            Err(problem) => tracing::warn!(%problem, "there are no speakers"),
        }
    }

    fn show(&mut self, picture: Option<FilmPicture>, canvas: Option<FilmCanvas>) {
        let shown = &mut self.shown;
        let is_same = shown.canvas == canvas;
        let is_new = picture.is_some();
        if let Some(picture) = picture {
            shown.last = Some(picture);
        }
        if is_same && !is_new {
            return;
        }

        let way = |canvas: &FilmCanvas| canvas.in_memory;
        if shown.canvas.as_ref().map(way) != canvas.as_ref().map(way) {
            shown.show = None;
        }
        shown.canvas = canvas;
        let Some(canvas) = canvas else {
            if std::mem::take(&mut shown.is_placed) {
                self.news.tell(PlayerNews::Placed(self.id, None));
            }
            return;
        };
        let Some(picture) = &shown.last else {
            return;
        };
        let picture = usual(picture, canvas.longest);
        let show = shown.show.get_or_insert_with(|| {
            Show::new(if canvas.in_memory {
                Way::Memory
            } else {
                Way::Card
            })
        });
        match show.show(&picture, canvas.longest) {
            Ok(None) => self.news.mention(PlayerNews::Picture(self.id)),
            Ok(Some(place)) => {
                shown.is_placed = true;
                let place = Place {
                    name: place.name,
                    width: place.size.width,
                    height: place.size.height,
                    is_on_card: place.way == Way::Card,
                };
                self.news.tell(PlayerNews::Placed(self.id, Some(place)));
            }
            Err(problem) => tracing::warn!(%problem, "a picture cannot be shown"),
        }
    }

    /// Up to where it has arrived, as far as that can be told from the size of the file.
    fn loaded_ms(&self, at_ms: u64) -> u64 {
        let share = self.shared.download.share();
        let Some((share, length_us)) = share.zip(self.length_us) else {
            return at_ms;
        };
        #[expect(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "it is about where it is"
        )]
        let loaded = (length_us as f64 / 1_000.0 * share) as u64;
        loaded.max(at_ms)
    }

    fn say(&mut self, moment: FilmMoment, now: Instant) {
        if let Some((said, at)) = &self.said {
            let is_same = said.state == moment.state;
            // A jump is seen at once, everything else is a little later.
            let is_near = moment.at_ms >= said.at_ms && moment.at_ms - said.at_ms < 1_000;
            if *said == moment || (is_same && is_near && now - *at < SAID_EVERY) {
                return;
            }
        }
        self.said = Some((moment, now));
        self.news.tell(PlayerNews::Now(self.id, moment));
    }
}

fn to_ms(us: i64) -> u64 {
    u64::try_from(us / 1_000).unwrap_or(0)
}

/// A picture whose colours mean what they do everywhere. It is made smaller before, which
/// leaves less to change.
fn usual(from: &FilmPicture, longest: u32) -> Arc<dyn Picture> {
    let picture = &from.picture;
    if from.written == Written::Bt601 && !from.is_full {
        return Arc::clone(picture);
    }
    let own = picture.size();
    let size = own
        .fit_into(Size::new(longest.max(2), longest.max(2)))
        .even();
    let mut changed = MemoryPicture::new(size);
    match picture.planes() {
        Some(planes) if size != own => {
            scale(planes, Part::all(own), changed.planes_mut(), size);
        }
        _ => match MemoryPicture::copy_of(&**picture) {
            Ok(copy) => changed = copy,
            Err(_) => return Arc::clone(picture),
        },
    }
    let size = changed.size();
    to_usual_colours(&mut changed.planes_mut(), size, from.written, from.is_full);
    Arc::new(changed)
}
