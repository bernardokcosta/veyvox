//! The voice of this client, from the microphone into the call.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use veyvox_audio::{Heard, Microphone, MonoPiece, PIECE};
use veyvox_call::engine::{CaptureNews, EngineNews, MicrophoneSetup};
use veyvox_rtc::{ProcessingSetup, SoundFeed};
use veyvox_voice::{Chain, Deep, MODEL, Setup};

use crate::{
    devices::sound_problem,
    echo::Echo,
    keeper::Device,
    news::News,
    samples::{from_whole, to_whole},
    voices::Voices,
};

fn voice_of(setup: &MicrophoneSetup) -> Setup {
    Setup {
        isolates: setup.isolates_voice,
        volume: setup.volume,
        gate: setup.gate,
        is_silenced: setup.is_silenced,
    }
}

/// The filter for voices, for who wants it. It takes some milliseconds to make.
fn filter_for(setup: &MicrophoneSetup) -> Option<Deep> {
    let filter = setup.isolates_voice.then(|| Deep::new(MODEL))?;
    filter
        .inspect_err(|error| tracing::error!(%error, "voices are isolated in the simple way"))
        .ok()
}

/// What to do from the next piece on.
struct Next {
    setup: Setup,
    filter: Option<Deep>,
}

/// What the thread of the microphone needs.
struct Ways {
    feed: SoundFeed,
    echo: Arc<Echo>,
    voices: Arc<Voices>,
    news: News,
    is_measured: Arc<AtomicBool>,
    next: Arc<Mutex<Option<Next>>>,
}

impl Ways {
    fn hear(&self, chain: &mut Chain, piece: &mut MonoPiece, heard: Heard) {
        let next = self.next.lock().take();
        if let Some(Next { setup, filter }) = next {
            chain.set(setup);
            if let Some(filter) = filter {
                chain.learn(filter);
            }
        }

        let mut whole = [0; PIECE];
        to_whole(piece, &mut whole);
        self.echo.work(&mut whole, heard.latency);
        from_whole(&whole, piece);

        let begin = Instant::now();
        let voice = chain.process(piece);
        chain.took(begin.elapsed(), PIECE);
        to_whole(piece, &mut whole);
        self.feed.push(&whole);

        self.voices.set_own(voice.is_voice);
        if let Some(level) = voice.level
            && self.is_measured.load(Ordering::Relaxed)
        {
            self.news.mention(EngineNews::Level {
                decibels: level.decibels,
                is_voice: level.is_voice,
            });
        }
    }
}

/// A microphone that was asked for.
pub(crate) struct Open {
    turn: u32,
    device: Option<String>,
    next: Arc<Mutex<Option<Next>>>,
    /// Whether it got its filter. One that was too slow is not made again.
    has_filter: bool,
    /// `None` if it could not be opened. Only another turn tries again.
    _microphone: Option<Microphone>,
}

/// Opens the microphone, and closes it.
pub(crate) struct Mouth {
    pub(crate) feed: SoundFeed,
    pub(crate) echo: Arc<Echo>,
    pub(crate) voices: Arc<Voices>,
    pub(crate) news: News,
    pub(crate) is_measured: Arc<AtomicBool>,
    pub(crate) open: Option<Open>,
}

impl Mouth {
    fn open(&self, setup: &MicrophoneSetup) -> Open {
        let next = Arc::new(Mutex::new(None));
        let ways = Ways {
            feed: self.feed.clone(),
            echo: Arc::clone(&self.echo),
            voices: Arc::clone(&self.voices),
            news: self.news.clone(),
            is_measured: Arc::clone(&self.is_measured),
            next: Arc::clone(&next),
        };
        let mut chain = Chain::new(voice_of(setup));
        let filter = filter_for(setup);
        let has_filter = filter.is_some();
        if let Some(filter) = filter {
            chain.learn(filter);
        }
        let turn = setup.turn;
        let (news, voices) = (self.news.clone(), Arc::clone(&self.voices));
        let opened = Microphone::open(
            setup.device.as_deref(),
            move |piece, heard| ways.hear(&mut chain, piece, heard),
            move |problem| {
                voices.set_own(false);
                news.tell(EngineNews::Capture(CaptureNews::MicrophoneFailed {
                    turn,
                    problem: sound_problem(problem),
                }));
            },
        );
        self.news.tell(EngineNews::Capture(match &opened {
            Ok(_) => CaptureNews::MicrophoneOpened { turn },
            Err(problem) => CaptureNews::MicrophoneFailed {
                turn,
                problem: sound_problem(*problem),
            },
        }));
        Open {
            turn,
            device: setup.device.clone(),
            next,
            has_filter,
            _microphone: opened.ok(),
        }
    }
}

impl Device for Mouth {
    type Wanted = Option<MicrophoneSetup>;

    fn follow(&mut self, wanted: &Self::Wanted) -> Option<Duration> {
        let Some(setup) = wanted else {
            if self.open.take().is_some() {
                self.voices.set_own(false);
            }
            return None;
        };

        self.echo.set(ProcessingSetup {
            cancels_echo: setup.cancels_echo,
            suppresses_noise: setup.suppresses_noise,
            levels: setup.levels,
        });
        let fits = |open: &Open| open.turn == setup.turn && open.device == setup.device;
        if let Some(open) = self.open.as_mut().filter(|open| fits(open)) {
            let filter = (!open.has_filter).then(|| filter_for(setup)).flatten();
            open.has_filter |= filter.is_some();
            let mut next = open.next.lock();
            // Nobody took the one before yet.
            let waiting = next.take().and_then(|next| next.filter);
            *next = Some(Next {
                setup: voice_of(setup),
                filter: filter.or(waiting),
            });
        } else {
            // The same device cannot always be opened twice.
            self.open = None;
            self.open = Some(self.open(setup));
        }
        None
    }
}
