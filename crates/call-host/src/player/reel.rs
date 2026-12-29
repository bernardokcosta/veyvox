//! What of a film is ready to be heard and seen, and what time it is in it.
//!
//! Pure rules: the thread that reads the file puts things in, speakers and the screen take
//! them out, and each says what time it is. Times in a film are microseconds from its
//! beginning.

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use veyvox_audio::{PIECE, RATE, StereoPiece};
use veyvox_call::player::FilmState;

/// How much sound there has to be before it begins, in frames.
const ENOUGH_SOUND: usize = RATE as usize / 5;
/// How much sound and how many pictures are made ahead.
const SOUND_AHEAD: usize = RATE as usize;
const PICTURES_AHEAD: usize = 6;
/// Films in which sound and pictures are far from each other in the file need more, up to
/// here. After that something is missing.
const MOST_SOUND: usize = 30 * RATE as usize;
const MOST_PICTURE_BYTES: usize = 256 * 1024 * 1024;

type Frame = [f32; 2];

/// Sound that belongs together.
#[derive(Debug, Clone)]
pub(super) enum Sound {
    Frames(Vec<Frame>),
    /// So many frames of nothing.
    Silence(usize),
}

impl Sound {
    pub(super) const fn length(&self) -> usize {
        match self {
            Self::Frames(frames) => frames.len(),
            Self::Silence(length) => *length,
        }
    }
}

#[derive(Debug)]
struct Queued {
    sound: Sound,
    /// Where in the film it begins.
    at_us: i64,
    /// How many frames of it were taken already.
    taken: usize,
}

/// A picture, with how much memory it needs.
pub(super) trait Weighty {
    fn bytes(&self) -> usize;
}

/// How the time in a film goes on.
#[derive(Debug, Clone, Copy)]
struct Clock {
    at_us: i64,
    /// When it is that time. `None` if it stands still. It can be later than now: that is
    /// when what was just given to the speakers is heard.
    since: Option<Instant>,
}

/// What a film has of one kind.
#[derive(Debug)]
struct Lane<T> {
    /// Whether the film has any of it.
    is_there: bool,
    ready: VecDeque<T>,
}

impl<T> Lane<T> {
    const fn new() -> Self {
        Self {
            is_there: false,
            ready: VecDeque::new(),
        }
    }
}

/// Everything about one film that several threads need. `P` is a picture.
#[derive(Debug)]
pub(super) struct Reel<P> {
    /// Whether speakers take the sound. Without them time goes on by itself.
    is_heard: bool,
    sounds: Lane<Queued>,
    pictures: Lane<(i64, P)>,
    /// Where it ends, once everything was read.
    end_us: Option<i64>,
    state: FilmState,
    /// Whether the next picture is shown whatever time it is, because there is none yet.
    is_blank: bool,
    clock: Clock,
    percent: u16,
    /// How loud it is to be, and how loud the last frame was.
    volume: f32,
    level: f32,
    /// Another one after every jump. What was read for an earlier one is of no use.
    round: u64,
}

impl<P: Weighty> Reel<P> {
    /// For a film that nothing is known of yet. Nothing is read before it is.
    pub(super) const fn new() -> Self {
        Self {
            is_heard: false,
            sounds: Lane::new(),
            pictures: Lane::new(),
            end_us: None,
            state: FilmState::Paused,
            is_blank: true,
            clock: Clock {
                at_us: 0,
                since: None,
            },
            percent: 100,
            volume: 1.0,
            level: 0.0,
            round: 0,
        }
    }

    /// What is in the film.
    pub(super) const fn know(&mut self, has_sound: bool, has_pictures: bool) {
        self.sounds.is_there = has_sound;
        self.pictures.is_there = has_pictures;
    }

    pub(super) const fn round(&self) -> u64 {
        self.round
    }

    pub(super) const fn percent(&self) -> u16 {
        self.percent
    }

    /// Where it goes on after a jump. Only that is meant: the time goes on afterwards.
    pub(super) const fn start_us(&self) -> i64 {
        self.clock.at_us
    }

    /// Whether somebody wants to hear it now.
    pub(super) const fn wants_speakers(&self) -> bool {
        self.sounds.is_there && matches!(self.state, FilmState::Waiting | FilmState::Playing)
    }

    const fn is_running(&self) -> bool {
        matches!(self.state, FilmState::Playing)
    }

    pub(super) const fn state(&self) -> FilmState {
        self.state
    }

    /// Where the film is.
    pub(super) fn position(&self, now: Instant) -> i64 {
        let Some(since) = self.clock.since else {
            return self.clock.at_us;
        };
        let speed = i64::from(self.percent);
        let gone = if now >= since {
            micros(now - since)
        } else {
            -micros(since - now)
        };
        self.clock.at_us + gone * speed / 100
    }

    pub(super) fn play(&mut self) {
        if self.state == FilmState::Paused {
            self.state = FilmState::Waiting;
        }
    }

    pub(super) fn pause(&mut self, now: Instant) {
        if self.state != FilmState::Over {
            self.stop(now, FilmState::Paused);
        }
    }

    /// Stands still from now on.
    fn stop(&mut self, now: Instant, state: FilmState) {
        self.clock = Clock {
            at_us: self.position(now),
            since: None,
        };
        self.state = state;
    }

    /// Goes somewhere else. Everything has to be read again from there. What was over does
    /// not begin again by itself.
    pub(super) fn jump(&mut self, at_us: i64) {
        self.sounds.ready.clear();
        self.pictures.ready.clear();
        self.end_us = None;
        self.state = match self.state {
            FilmState::Paused | FilmState::Over => FilmState::Paused,
            FilmState::Waiting | FilmState::Playing => FilmState::Waiting,
        };
        self.is_blank = true;
        self.clock = Clock { at_us, since: None };
        self.round += 1;
    }

    pub(super) fn set_volume(&mut self, percent: u16) {
        self.volume = f32::from(percent.min(100)) / 100.0;
    }

    /// What is ready was made for the old speed, so this is a jump to where it is.
    pub(super) fn set_speed(&mut self, percent: u16, now: Instant) {
        let position = self.position(now);
        self.percent = percent;
        self.jump(position);
    }

    /// Whether there are speakers from now on.
    pub(super) fn set_heard(&mut self, is_heard: bool, now: Instant) {
        if self.is_heard != is_heard {
            self.stop(now, self.state);
            self.is_heard = is_heard;
            if self.is_running() && !is_heard {
                self.clock.since = Some(now);
            }
        }
    }

    /// Whether more is to be read now.
    pub(super) fn needs_more(&self) -> bool {
        if self.end_us.is_some() {
            return false;
        }
        let sound = self.sound_ahead();
        let bytes: usize = self.pictures.ready.iter().map(|(_, it)| it.bytes()).sum();
        if sound >= MOST_SOUND || bytes >= MOST_PICTURE_BYTES {
            return false;
        }
        (self.sounds.is_there && sound < SOUND_AHEAD)
            || (self.pictures.is_there && self.pictures.ready.len() < PICTURES_AHEAD)
    }

    fn sound_ahead(&self) -> usize {
        let ahead = |queued: &Queued| queued.sound.length() - queued.taken;
        self.sounds.ready.iter().map(ahead).sum()
    }

    pub(super) fn add_sound(&mut self, at_us: i64, sound: Sound) {
        if sound.length() > 0 {
            self.sounds.ready.push_back(Queued {
                sound,
                at_us,
                taken: 0,
            });
        }
    }

    pub(super) fn add_picture(&mut self, at_us: i64, picture: P) {
        self.pictures.ready.push_back((at_us, picture));
    }

    /// There is nothing more in the file. The last picture is seen until this time.
    pub(super) const fn end(&mut self, at_us: i64) {
        self.end_us = Some(at_us);
    }

    /// Begins, waits or ends, if it is time to. To be asked whenever something changed.
    pub(super) fn go_on(&mut self, now: Instant) {
        if self.is_running() {
            self.leave_out_unheard(now);
            let end = self.end_us.filter(|end| self.position(now) >= *end);
            let is_late =
                self.pictures.is_there && self.end_us.is_none() && self.pictures.ready.is_empty();
            if let Some(at_us) = end
                && self.sounds.ready.is_empty()
                && self.pictures.ready.is_empty()
            {
                self.state = FilmState::Over;
                self.clock = Clock { at_us, since: None };
            } else if is_late && !self.can_wait_for_pictures() {
                self.stop(now, FilmState::Waiting);
            }
        } else if self.state == FilmState::Waiting && self.is_ready() {
            self.state = FilmState::Playing;
            if !self.takes_time_from_sound() {
                self.clock.since = Some(now);
            }
        }
    }

    /// Sound goes on while a slow computer makes the next picture.
    fn can_wait_for_pictures(&self) -> bool {
        self.takes_time_from_sound()
    }

    /// Speakers say what time it is, as long as they have something to play.
    fn takes_time_from_sound(&self) -> bool {
        self.is_heard && !self.sounds.ready.is_empty()
    }

    /// Whether there is enough to begin, or as much as there will be.
    pub(super) fn is_ready(&self) -> bool {
        let has_sound = !self.sounds.is_there || self.sound_ahead() >= ENOUGH_SOUND;
        let has_pictures = !self.pictures.is_there || !self.pictures.ready.is_empty();
        !self.needs_more() || (has_sound && has_pictures)
    }

    /// Without speakers sound goes away when its time has come.
    fn leave_out_unheard(&mut self, now: Instant) {
        if self.is_heard {
            return;
        }
        let position = self.position(now);
        while let Some(first) = self.sounds.ready.front() {
            let length = frames_to_us(first.sound.length(), self.percent);
            if first.at_us + length > position {
                return;
            }
            self.sounds.ready.pop_front();
        }
    }

    /// Writes the next piece for speakers, which is heard after `latency`.
    pub(super) fn fill(&mut self, piece: &mut StereoPiece, latency: Duration, now: Instant) {
        // The last piece before it stands still becomes silent and does not end at once.
        let is_audible = self.level > 0.0;
        if !self.is_running() && !is_audible {
            return;
        }

        let mut first = None;
        let mut frames = piece.as_chunks_mut::<2>().0.iter_mut();
        let mut filled = 0;
        while let Some(queued) = self.sounds.ready.front_mut() {
            if filled == PIECE {
                break;
            }
            let at_us = queued.at_us + frames_to_us(queued.taken, self.percent);
            first.get_or_insert(at_us);
            let count = (queued.sound.length() - queued.taken).min(PIECE - filled);
            if let Sound::Frames(sound) = &queued.sound {
                let own = sound[queued.taken..].iter().take(count);
                for (to, from) in frames.by_ref().take(count).zip(own) {
                    *to = *from;
                }
            } else {
                frames.by_ref().take(count).for_each(|to| *to = [0.0; 2]);
            }
            filled += count;
            queued.taken += count;
            if queued.taken == queued.sound.length() {
                self.sounds.ready.pop_front();
            }
        }

        let level = if self.is_running() { self.volume } else { 0.0 };
        change_level(piece, self.level, level);
        self.level = level;
        if !self.is_running() {
            return;
        }
        if let Some(at_us) = first {
            self.clock = Clock {
                at_us,
                since: Some(now + latency),
            };
        }
        if filled < PIECE && self.end_us.is_none() {
            // More comes later, and time waits for it.
            self.stop(now, FilmState::Waiting);
            self.level = 0.0;
        }
    }

    /// Whether a picture could be shown now.
    pub(super) fn has_due(&self, now: Instant) -> bool {
        let position = self.position(now);
        let is_due =
            |(at_us, _): &(i64, P)| (self.is_running() && *at_us <= position) || self.is_blank;
        self.pictures.ready.front().is_some_and(is_due)
    }

    /// The picture to show now, if it is another one than before.
    pub(super) fn due(&mut self, now: Instant) -> Option<P> {
        let mut due = None;
        while self.has_due(now) {
            self.is_blank = false;
            due = self.pictures.ready.pop_front();
        }
        due.map(|(_, picture)| picture)
    }

    /// How long until the next picture is due, or the end.
    pub(super) fn until_next(&self, now: Instant) -> Option<Duration> {
        if !self.is_running() {
            return None;
        }
        let next = self.pictures.ready.front().map(|(at_us, _)| *at_us);
        let at_us = next.or(self.end_us)?;
        let left = (at_us - self.position(now)).max(0) * 100 / i64::from(self.percent.max(1));
        u64::try_from(left).ok().map(Duration::from_micros)
    }
}

fn micros(time: Duration) -> i64 {
    i64::try_from(time.as_micros()).unwrap_or(i64::MAX)
}

/// How much of a film so many frames are at a speed.
pub(super) fn frames_to_us(frames: usize, percent: u16) -> i64 {
    let frames = i64::try_from(frames).unwrap_or(i64::MAX / 1_000_000);
    frames * 1_000_000 / i64::from(RATE) * i64::from(percent) / 100
}

/// Goes from one level to another within a piece.
fn change_level(piece: &mut StereoPiece, from: f32, to: f32) {
    #[expect(clippy::cast_precision_loss, reason = "a piece is short")]
    let step = (to - from) / PIECE as f32;
    let mut level = from;
    for frame in piece.as_chunks_mut::<2>().0 {
        level += step;
        for sample in frame {
            *sample *= level;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: i64 = 1_000;
    const NONE: Duration = Duration::ZERO;

    /// A picture that is only its number.
    #[derive(Debug, PartialEq, Eq)]
    struct Number(u32);

    impl Weighty for Number {
        fn bytes(&self) -> usize {
            1
        }
    }

    type Film = Reel<Number>;

    fn film(has_sound: bool, has_pictures: bool) -> Film {
        let mut film = Film::new();
        film.know(has_sound, has_pictures);
        film
    }

    fn after(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    fn add_pictures(film: &mut Film, numbers: std::ops::Range<u32>) {
        for number in numbers {
            film.add_picture(i64::from(number) * 40 * MS, Number(number));
        }
    }

    fn sound(ms: usize) -> Sound {
        Sound::Frames(vec![[0.5; 2]; ms * RATE as usize / 1_000])
    }

    /// Ten milliseconds of what is heard.
    fn hear(film: &mut Film, latency: Duration, now: Instant) -> StereoPiece {
        let mut piece = [0.0; 2 * PIECE];
        film.fill(&mut piece, latency, now);
        piece
    }

    #[test]
    fn a_film_without_sound_goes_by_the_clock() {
        let start = Instant::now();
        let mut film = film(false, true);
        add_pictures(&mut film, 0..3);
        assert_eq!(film.due(start), Some(Number(0)));
        assert_eq!(film.due(after(start, 500)), None);

        film.play();
        film.go_on(start);
        assert_eq!(film.state(), FilmState::Playing);
        assert_eq!(film.until_next(start), Some(Duration::from_millis(40)));
        assert_eq!(film.due(after(start, 39)), None);
        assert_eq!(film.due(after(start, 40)), Some(Number(1)));
        assert_eq!(film.position(after(start, 40)), 40 * MS);
    }

    #[test]
    fn pictures_that_are_too_late_are_left_out() {
        let start = Instant::now();
        let mut film = film(false, true);
        add_pictures(&mut film, 0..5);
        film.play();
        film.go_on(start);
        assert_eq!(film.due(start), Some(Number(0)));
        assert_eq!(film.due(after(start, 125)), Some(Number(3)));
    }

    #[test]
    fn pictures_follow_what_is_heard_and_not_what_is_given_to_the_speakers() {
        let start = Instant::now();
        let mut film = film(true, true);
        film.set_heard(true, start);
        add_pictures(&mut film, 0..5);
        film.add_sound(0, sound(1_000));
        film.play();
        film.go_on(start);
        assert_eq!(film.due(start), Some(Number(0)));

        // Nothing moves before the speakers ask.
        assert_eq!(film.position(after(start, 300)), 0);
        hear(&mut film, Duration::from_millis(100), after(start, 300));
        assert_eq!(film.position(after(start, 400)), 0);
        assert_eq!(film.due(after(start, 439)), None);
        assert_eq!(film.due(after(start, 440)), Some(Number(1)));
    }

    #[test]
    fn it_begins_only_when_there_is_enough_of_both() {
        let start = Instant::now();
        let mut film = film(true, true);
        film.play();
        film.add_sound(0, sound(100));
        film.go_on(start);
        assert_eq!(film.state(), FilmState::Waiting);

        film.add_sound(100 * MS, sound(100));
        film.go_on(start);
        assert_eq!(film.state(), FilmState::Waiting);

        add_pictures(&mut film, 0..1);
        film.go_on(start);
        assert_eq!(film.state(), FilmState::Playing);
    }

    #[test]
    fn a_film_that_arrives_too_slowly_waits_and_goes_on_where_it_was() {
        let start = Instant::now();
        let mut film = film(true, false);
        film.set_heard(true, start);
        film.play();
        film.add_sound(0, sound(205));
        film.go_on(start);
        for piece in 0..21 {
            hear(&mut film, NONE, after(start, piece * 10));
        }
        assert_eq!(film.state(), FilmState::Waiting);
        let position = film.position(after(start, 5_000));
        assert_eq!(position, 200 * MS);

        film.add_sound(205 * MS, sound(500));
        film.go_on(after(start, 5_000));
        assert_eq!(film.state(), FilmState::Playing);
        hear(&mut film, NONE, after(start, 5_000));
        assert_eq!(film.position(after(start, 5_000)), 205 * MS);
    }

    #[test]
    fn it_is_over_when_everything_was_heard_and_seen() {
        let start = Instant::now();
        let mut film = film(true, true);
        film.set_heard(true, start);
        film.add_sound(0, sound(20));
        add_pictures(&mut film, 0..2);
        film.end(80 * MS);
        film.play();
        film.go_on(start);
        let latency = Duration::from_millis(50);
        for piece in 0..3 {
            hear(&mut film, latency, after(start, piece * 10));
        }
        film.go_on(after(start, 30));
        assert_eq!(film.state(), FilmState::Playing);

        // The pictures go on after the sound.
        assert_eq!(film.due(after(start, 50)), Some(Number(0)));
        assert_eq!(film.due(after(start, 95)), Some(Number(1)));
        film.go_on(after(start, 95));
        assert_eq!(film.state(), FilmState::Playing);
        film.go_on(after(start, 131));
        assert_eq!(film.state(), FilmState::Over);
        assert_eq!(film.position(after(start, 900)), 80 * MS);
    }

    #[test]
    fn a_pause_fades_out_and_time_stands_still() {
        let start = Instant::now();
        let mut film = film(true, false);
        film.set_heard(true, start);
        film.play();
        film.add_sound(0, sound(1_000));
        film.go_on(start);
        hear(&mut film, NONE, start);
        let loud = hear(&mut film, NONE, after(start, 10));
        assert!((loud[100] - 0.5).abs() < 1e-3);

        film.pause(after(start, 15));
        assert_eq!(film.state(), FilmState::Paused);
        let last = hear(&mut film, NONE, after(start, 20));
        assert!(last[0] > 0.4 && last[2 * PIECE - 1].abs() < 1e-3);
        assert!(
            hear(&mut film, NONE, after(start, 30))
                .iter()
                .all(|it| it.abs() < f32::EPSILON)
        );
        assert_eq!(film.position(after(start, 900)), 15 * MS);
    }

    #[test]
    fn a_jump_shows_the_picture_there_even_if_it_does_not_play() {
        let start = Instant::now();
        let mut film = film(false, true);
        add_pictures(&mut film, 0..3);
        film.due(start);
        let round = film.round();

        film.jump(400 * MS);
        assert_ne!(film.round(), round);
        assert_eq!(film.position(start), 400 * MS);
        assert_eq!(film.due(start), None);
        add_pictures(&mut film, 10..12);
        assert_eq!(film.due(start), Some(Number(10)));
        assert_eq!(film.due(start), None);
        assert_eq!(film.state(), FilmState::Paused);
    }

    #[test]
    fn a_faster_film_is_through_earlier() {
        let start = Instant::now();
        let mut film = film(false, true);
        film.set_speed(200, start);
        add_pictures(&mut film, 0..6);
        film.play();
        film.go_on(start);
        film.due(start);
        assert_eq!(film.until_next(start), Some(Duration::from_millis(20)));
        assert_eq!(film.position(after(start, 100)), 200 * MS);
    }

    #[test]
    fn a_film_is_seen_without_speakers() {
        let start = Instant::now();
        let mut film = film(true, false);
        film.add_sound(0, sound(300));
        film.end(300 * MS);
        film.play();
        film.go_on(start);
        assert_eq!(film.position(after(start, 200)), 200 * MS);
        film.go_on(after(start, 299));
        assert_eq!(film.state(), FilmState::Playing);
        film.go_on(after(start, 301));
        film.go_on(after(start, 302));
        assert_eq!(film.state(), FilmState::Over);
    }

    #[test]
    fn no_more_is_read_than_is_needed_soon() {
        let mut film = film(true, true);
        assert!(film.needs_more());
        film.add_sound(0, Sound::Silence(SOUND_AHEAD));
        assert!(film.needs_more());
        add_pictures(&mut film, 0..6);
        assert!(!film.needs_more());

        // Pictures that never come are not waited for without an end.
        film.jump(0);
        film.add_sound(0, Sound::Silence(MOST_SOUND));
        assert!(!film.needs_more());
    }

    #[test]
    fn it_is_as_loud_as_somebody_wants() {
        let start = Instant::now();
        let mut film = film(true, false);
        film.set_heard(true, start);
        film.set_volume(50);
        film.play();
        film.add_sound(0, sound(1_000));
        film.go_on(start);
        hear(&mut film, NONE, start);
        let piece = hear(&mut film, NONE, after(start, 10));
        assert!((piece[0] - 0.25).abs() < 1e-3);
    }
}
