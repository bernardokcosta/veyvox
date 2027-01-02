//! People in calls who are none: a tone and a picture in place of devices.

#![allow(
    dead_code,
    clippy::allow_attributes,
    reason = "each test needs another part of it"
)]

use std::{
    collections::{BTreeSet, HashMap},
    sync::{
        Arc, LazyLock, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;
use tokio::{sync::mpsc, time::timeout};
use veyvox_call::{
    engine::{
        CaptureNews, Counters, EngineNews, EngineOrder, Link as Media, LinkNews, Report,
        ScreenSetup, Setup,
    },
    quality::ScreenCodec,
    session::{Action, Session, Surroundings},
    settings::CallSettings,
};
use veyvox_client::{
    Token,
    connection::Notice,
    link::{Link, Speaker, http_client},
};
use veyvox_domain::ids::UserId;
use veyvox_protocol::{ServerEvent, VoiceAction};
use veyvox_rtc::{
    Audience, CHANNELS_HEARD, FRAME, Feeds, Links, PictureSink, RATE, Remote, Rtc, SoundSink,
    Teller,
};
use veyvox_video::{Codecs, Decoder, Encoder, MemoryPicture, Picture, Profile, Size};

pub const TONE: f32 = 440.0;
pub const LOUDNESS: f32 = 0.4;
pub const SCREEN: Size = Size::new(1_280, 720);
/// How bright the shared picture is, which nothing on the way may change much.
pub const BRIGHTNESS: u8 = 180;

/// Only the codecs that WebRTC has itself.
pub struct NoCodecs;

impl Codecs for NoCodecs {
    fn encodes(&self) -> Vec<Profile> {
        Vec::new()
    }
    fn decodes(&self) -> Vec<Profile> {
        Vec::new()
    }
    fn encoder(&self, _profile: Profile) -> Option<Box<dyn Encoder>> {
        None
    }
    fn decoder(&self, _profile: Profile) -> Option<Box<dyn Decoder>> {
        None
    }
}

/// What came of somebody lately.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Came {
    pub pieces: usize,
    /// From 0 to 1.
    pub loudness: f32,
    pub crossings: usize,
    pub pictures: usize,
    pub size: Option<Size>,
    pub brightness: u8,
}

/// When something came, and what it was.
#[derive(Debug, Clone, Copy)]
pub struct Arrival {
    pub at: Instant,
    pub remote: Remote,
    /// Of a picture.
    pub size: Option<Size>,
    /// Bright in the middle, or loud.
    pub is_signal: bool,
}

#[derive(Default)]
pub struct Room(pub Mutex<HashMap<Remote, Came>>, pub Mutex<Vec<Arrival>>);

struct Witness(Arc<Room>, Remote);

impl Room {
    /// Writes down that something came. Old ones go when there are very many.
    fn note(&self, remote: Remote, size: Option<Size>, is_signal: bool) {
        const MOST: usize = 50_000;

        let mut all = self.1.lock().unwrap();
        if all.len() < MOST {
            all.push(Arrival {
                at: Instant::now(),
                remote,
                size,
                is_signal,
            });
        }
    }

    pub fn of(&self, remote: Remote) -> Came {
        let all = self.0.lock().unwrap();
        all.get(&remote).copied().unwrap_or_default()
    }

    pub fn forget(&self) {
        self.0.lock().unwrap().clear();
    }
}

struct Everybody(Arc<Room>);

impl Audience for Everybody {
    fn listen(&self, remote: Remote) -> Arc<dyn SoundSink> {
        Arc::new(Witness(Arc::clone(&self.0), remote))
    }
    fn look(&self, remote: Remote) -> Arc<dyn PictureSink> {
        Arc::new(Witness(Arc::clone(&self.0), remote))
    }
}

impl SoundSink for Witness {
    fn samples(&self, samples: &[i16]) {
        assert_eq!(samples.len(), FRAME * CHANNELS_HEARD);
        let left: Vec<f32> = samples
            .chunks(CHANNELS_HEARD)
            .map(|both| f32::from(both[0]) / f32::from(i16::MAX))
            .collect();
        let mut all = self.0.0.lock().unwrap();
        let came = all.entry(self.1).or_default();
        came.pieces += 1;
        came.loudness = left.iter().fold(0.0, |most, one| one.abs().max(most));
        let is_loud = came.loudness > LOUDNESS / 2.0;
        came.crossings += left.windows(2).filter(|two| two[0] * two[1] < 0.0).count();
        drop(all);
        self.0.note(self.1, None, is_loud);
    }
}

impl PictureSink for Witness {
    fn picture(&self, picture: Arc<dyn Picture>) {
        let copy = MemoryPicture::copy_of(&*picture).unwrap();
        let size = copy.size();
        let middle = (size.width * (size.height / 2) + size.width / 2) as usize;
        let brightness = copy.planes().unwrap().y[middle];
        let mut all = self.0.0.lock().unwrap();
        let came = all.entry(self.1).or_default();
        came.pictures += 1;
        came.size = Some(size);
        came.brightness = brightness;
        drop(all);
        self.0.note(self.1, Some(size), brightness > 128);
    }
}

/// Tells what happens on.
struct Told(mpsc::UnboundedSender<EngineNews>);

impl Teller for Told {
    fn tell(&self, link: Media, news: LinkNews) {
        let _ = self.0.send(EngineNews::Link(link, news));
    }
    fn count(&self, link: Media, counters: Counters) {
        let _ = self.0.send(EngineNews::Counters(link, counters));
    }
    fn report(&self, link: Media, report: Report) {
        let _ = self.0.send(EngineNews::Report(link, report));
    }
}

/// What is on a screen at a time, in pieces of 10 ms, if it is another picture than before. Also
/// gets how large it may be.
pub type Show = dyn Fn(u32, Size) -> Option<Arc<dyn Picture>> + Send + Sync;
/// Whether a screen can be heard at that time.
pub type Sound = dyn Fn(u32) -> bool + Send + Sync;

/// Something else on a screen than the usual picture.
pub struct Film {
    pub size: Size,
    pub show: Box<Show>,
    pub sound: Box<Sound>,
}

impl Film {
    /// How large it is captured.
    fn size_in(&self, screen: &ScreenSetup) -> Size {
        screen.capture.size.map_or(self.size, |(width, height)| {
            self.size.fit_into(Size::new(width, height))
        })
    }
}

/// Devices that give a tone and a picture.
struct Devices {
    film: Arc<OnceLock<Film>>,
    start: Instant,
    setup: Arc<Mutex<Setup>>,
    ends: Arc<AtomicBool>,
}

impl Devices {
    fn start(feeds: Feeds) -> Self {
        let setup = Arc::new(Mutex::new(Setup::default()));
        let ends = Arc::new(AtomicBool::new(false));
        let (wanted, is_over) = (Arc::clone(&setup), Arc::clone(&ends));
        let film = Arc::new(OnceLock::<Film>::new());
        let of_thread = Arc::clone(&film);
        let start = Instant::now();
        thread::spawn(move || {
            for piece in 0_u32.. {
                if is_over.load(Ordering::Relaxed) {
                    break;
                }
                thread::sleep(
                    (start + Duration::from_millis(10) * piece)
                        .saturating_duration_since(Instant::now()),
                );
                let wanted = wanted.lock().unwrap().clone();
                if let Some(microphone) = wanted.microphone {
                    let loudness = if microphone.is_silenced {
                        0.0
                    } else {
                        LOUDNESS
                    };
                    feeds.microphone.push(&tone(piece, loudness));
                }
                let at = i64::from(piece) * 10_000 + 1;
                if let Some(film) = of_thread.get() {
                    let Some(screen) = &wanted.screen else {
                        continue;
                    };
                    if let Some(picture) = (film.show)(piece, film.size_in(screen)) {
                        feeds.screen.push(&picture, at);
                    }
                    let loudness = if (film.sound)(piece) { LOUDNESS } else { 0.0 };
                    let both = tone(piece, loudness).into_iter().flat_map(|one| [one; 2]);
                    feeds.screen_sound.push(&both.collect::<Vec<_>>());
                } else if wanted.screen.is_some() && piece % 3 == 0 {
                    feeds
                        .screen
                        .push(&(picture(piece, SCREEN) as Arc<dyn Picture>), at);
                }
                if wanted.camera.is_some() && piece % 3 == 0 {
                    feeds
                        .camera
                        .push(&(picture(piece, SCREEN) as Arc<dyn Picture>), at);
                }
            }
        });
        Self {
            film,
            start,
            setup,
            ends,
        }
    }
}

impl Drop for Devices {
    fn drop(&mut self) {
        self.ends.store(true, Ordering::Relaxed);
    }
}

/// Something bright with a strip in which everything moves. If it were easy to send, nobody
/// would find out how much room there is, and the largest form would not be sent.
fn picture(piece: u32, size: Size) -> Arc<MemoryPicture> {
    static NOISE: LazyLock<Vec<u8>> = LazyLock::new(|| {
        std::iter::successors(Some(1_u32), |last| {
            Some(last.wrapping_mul(1_664_525).wrapping_add(1_013_904_223))
        })
        .map(|number| 100 + (number >> 26) as u8)
        .take(1 << 20)
        .collect()
    });

    let mut picture = MemoryPicture::new(size);
    let light = picture.planes_mut().y;
    let (moving, still) = light.split_at_mut(light.len() / 32);
    let start = piece.wrapping_mul(7_919) as usize % (NOISE.len() - moving.len());
    moving.copy_from_slice(&NOISE[start..][..moving.len()]);
    still.fill(BRIGHTNESS);
    Arc::new(picture)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "a tone"
)]
fn tone(piece: u32, loudness: f32) -> Vec<i16> {
    let first = piece as usize * FRAME;
    (first..first + FRAME)
        .map(|index| {
            let turn = (index % RATE as usize) as f32 * TONE / RATE as f32;
            ((turn * std::f32::consts::TAU).sin() * loudness * f32::from(i16::MAX)) as i16
        })
        .collect()
}

/// Somebody with a client.
pub struct Person {
    pub id: UserId,
    pub session: Session,
    pub link: Link,
    pub speaker: Speaker,
    pub links: Links,
    pub news: mpsc::UnboundedReceiver<EngineNews>,
    devices: Devices,
    pub saw: Arc<Room>,
    pub seats: BTreeSet<UserId>,
    pub start: Instant,
    pub counters: Option<Counters>,
}

impl Person {
    pub fn new(rtc: &Rtc, origin: &str, account: &Value, codec: ScreenCodec) -> Self {
        let token = Token::new(account["token"].as_str().unwrap().to_owned());
        let link = Link::open(http_client().unwrap(), origin.parse().unwrap(), &token);
        let (tell, news) = mpsc::unbounded_channel();
        let feeds = rtc.feeds();
        let saw = Arc::new(Room::default());
        let mut settings = CallSettings::default();
        settings.screen.codec = codec;
        settings.screen.share_audio = true;
        Self {
            id: serde_json::from_value(account["user"]["id"].clone()).unwrap(),
            session: Session::new(settings),
            speaker: link.speaker(),
            link,
            links: Links::new(
                rtc.clone(),
                feeds.clone(),
                Arc::new(Everybody(Arc::clone(&saw))),
                Arc::new(Told(tell)),
                Arc::new(AtomicBool::new(true)),
            ),
            news,
            devices: Devices::start(feeds),
            saw,
            seats: BTreeSet::new(),
            start: Instant::now(),
            counters: None,
        }
    }

    /// Has something else on the screen. Says when its time began.
    pub fn show(&self, film: Film) -> Instant {
        assert!(self.devices.film.set(film).is_ok(), "there is one");
        self.devices.start
    }

    pub fn act(&mut self, act: impl FnOnce(&mut Session, Duration)) {
        act(&mut self.session, self.start.elapsed());
        self.settle();
    }

    fn settle(&mut self) {
        while let Some(action) = self.session.next_action() {
            match action {
                Action::Say(event) => assert!(self.speaker.say(event)),
                Action::Order(EngineOrder::Link(link, order)) => {
                    tracing::debug!(%self.id, ?order, "order");
                    self.links.order(link, order);
                }
                Action::Order(EngineOrder::Setup(setup)) => self.set_up(*setup),
                Action::Notice(notice) => panic!("{notice:?}"),
                other => tracing::debug!(%self.id, ?other, "left out"),
            }
        }
    }

    #[expect(clippy::needless_pass_by_value, reason = "orders are given away")]
    fn set_up(&mut self, setup: Setup) {
        let old = std::mem::replace(&mut *self.devices.setup.lock().unwrap(), setup.clone());
        let mut news = Vec::new();
        if let Some(turn) = setup.microphone.as_ref().map(|it| it.turn)
            && old.microphone.is_none_or(|old| old.turn != turn)
        {
            news.push(CaptureNews::MicrophoneOpened { turn });
        }
        if let Some(turn) = setup.camera.as_ref().map(|it| it.turn)
            && old.camera.is_none_or(|old| old.turn != turn)
        {
            let (width, height) = (SCREEN.width, SCREEN.height);
            news.push(CaptureNews::CameraOpened {
                turn,
                width,
                height,
            });
        }
        if let Some(screen) = &setup.screen {
            let film = self.devices.film.get();
            let size = |screen| film.map_or(SCREEN, |film| film.size_in(screen));
            let turn = screen.turn;
            let old = old.screen.as_ref().filter(|old| old.turn == turn);
            if old.is_none_or(|old| size(old) != size(screen)) {
                let Size { width, height } = size(screen);
                news.push(CaptureNews::ScreenOpened {
                    turn,
                    width,
                    height,
                });
            }
            if screen.has_sound && old.is_none_or(|old| !old.has_sound) {
                news.push(CaptureNews::SoundOpened { turn });
            }
        }
        for news in news {
            let now = self.start.elapsed();
            self.session.heard(EngineNews::Capture(news), now);
        }
    }

    /// Does what there is to do for a moment.
    pub async fn live(&mut self) {
        if let Ok(Some(notice)) = timeout(Duration::from_millis(5), self.link.next()).await {
            self.notice(notice);
        }
        while let Ok(news) = self.news.try_recv() {
            match &news {
                EngineNews::Counters(_, counters) => self.counters = Some(*counters),
                news => tracing::debug!(%self.id, ?news, "news"),
            }
            self.act(|session, now| session.heard(news, now));
        }
        let now = self.start.elapsed();
        if self.session.next_timer().is_some_and(|at| at <= now) {
            self.act(Session::wake);
        }
    }

    fn notice(&mut self, notice: Notice) {
        match notice {
            Notice::Online(is_online) => {
                self.act(|session, now| session.set_online(is_online, now));
            }
            Notice::Event(event) => {
                if let ServerEvent::VoiceStateUpdate {
                    user_id, action, ..
                } = &*event
                {
                    match action {
                        VoiceAction::Join => self.seats.insert(*user_id),
                        VoiceAction::Leave => self.seats.remove(user_id),
                    };
                    let around = Surroundings {
                        people: self.seats.clone(),
                        ..Surroundings::default()
                    };
                    self.act(|session, now| session.set_surroundings(around, now));
                }
                self.act(|session, now| session.told(&event, now));
            }
            other => panic!("{other:?}"),
        }
    }
}

/// Plays what everybody in this process hears, in real time.
pub fn play() {
    thread::spawn(|| {
        let mut next = Instant::now();
        loop {
            next += Duration::from_millis(10);
            thread::sleep(next.saturating_duration_since(Instant::now()));
            veyvox_rtc::pull();
        }
    });
}
