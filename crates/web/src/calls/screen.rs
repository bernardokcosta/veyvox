//! What this computer shares: a screen, a window or a tab, and what is heard in it.
//!
//! The browser asks what it should be, once for the pictures and the sound together.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use serde_json::{Value, json};
use veyvox_call::{
    engine::{CaptureNews, Problem, ScreenSetup, View},
    quality::CapturePlan,
};
use veyvox_protocol::media::Source;

use super::{
    camera::put_up,
    capture::{Captured, Feeds, first, open_screen, problem_of, wishes_of},
    gallery::Gallery,
    inbox::Inbox,
    news::News,
};

const VIEW: View = View {
    user_id: None,
    source: Source::Screen,
};
/// Fewer pictures per second than this look broken, whatever the encoder would like.
const LEAST_RATE: u32 = 15;

struct Opened {
    turn: u32,
    plan: CapturePlan,
    pictures: Captured,
    /// `None` if there is none in what was chosen.
    sound: Option<Captured>,
    has_sound: bool,
}

/// Captures what is shared.
pub(super) struct Screen {
    inbox: Rc<Inbox<Option<ScreenSetup>>>,
    feeds: Rc<Feeds>,
    gallery: Rc<Gallery>,
    news: Rc<News>,
    opened: RefCell<Option<Opened>>,
    /// The last one that could not be captured. Only another turn tries again.
    failed: Cell<Option<u32>>,
    has_ended: Rc<Cell<bool>>,
    has_sound_ended: Rc<Cell<bool>>,
}

impl Screen {
    pub(super) fn begin(feeds: Rc<Feeds>, gallery: Rc<Gallery>, news: Rc<News>) -> Rc<Self> {
        let screen = Rc::new(Self {
            inbox: Rc::new(Inbox::new()),
            feeds,
            gallery,
            news,
            opened: RefCell::default(),
            failed: Cell::new(None),
            has_ended: Rc::default(),
            has_sound_ended: Rc::default(),
        });
        let worker = Rc::clone(&screen);
        wasm_bindgen_futures::spawn_local(async move {
            loop {
                let wanted = worker.inbox.next().await;
                worker.follow(wanted).await;
            }
        });
        screen
    }

    pub(super) fn want(&self, setup: Option<ScreenSetup>) {
        self.inbox.put(setup);
    }

    async fn follow(&self, wanted: Option<ScreenSetup>) {
        let Some(setup) = wanted else {
            self.close();
            return;
        };
        if self.failed.get() == Some(setup.turn) {
            return;
        }
        let present = self.opened.borrow().as_ref().map(|it| it.turn);
        if present != Some(setup.turn) {
            self.close();
            if let Err(problem) = self.open(&setup).await {
                self.fail(setup.turn, problem);
                return;
            }
        }
        if self.has_ended.replace(false) {
            // Somebody ended it where the browser shows that something is shared.
            self.close();
            self.fail(setup.turn, Problem::Missing);
            return;
        }

        let Some(mut opened) = self.opened.take() else {
            return;
        };
        opened.pictures.set_hint(hint(&setup));
        if opened.plan != setup.capture {
            opened.plan = setup.capture;
            opened.pictures.apply(&pictures_of(setup.capture)).await;
        }
        self.follow_sound(&mut opened, &setup);
        *self.opened.borrow_mut() = Some(opened);
    }

    async fn open(&self, setup: &ScreenSetup) -> Result<(), Problem> {
        let wishes = json!({
            // Browsers take no lower limits before they know what it is.
            "video": wishes_of(setup.capture),
            // Whether it is sent is decided later, but it cannot be asked for later.
            "audio": {
                "restrictOwnAudio": true,
                "echoCancellation": false,
                "noiseSuppression": false,
                "autoGainControl": false,
                "channelCount": 2,
            },
        });
        let stream = open_screen(&wishes).await.map_err(|error| {
            tracing::info!(?error, "nothing is shared");
            // Browsers say the same whether somebody or the system refuses.
            match problem_of(&error) {
                Problem::Denied => Problem::Cancelled,
                problem => problem,
            }
        })?;
        let captured = |track, has_ended: &Rc<Cell<bool>>| {
            let (has_ended, inbox) = (Rc::clone(has_ended), Rc::clone(&self.inbox));
            Captured::new(track, move || {
                has_ended.set(true);
                inbox.again();
            })
        };
        let pictures = first(&stream.get_video_tracks()).ok_or(Problem::Failed)?;
        let pictures = captured(pictures, &self.has_ended);
        pictures.set_hint(hint(setup));
        let sound = first(&stream.get_audio_tracks());
        let sound = sound.map(|track| {
            // Nothing is captured before somebody wants it.
            track.set_enabled(false);
            captured(track, &self.has_sound_ended)
        });

        let (turn, news) = (setup.turn, Rc::clone(&self.news));
        self.feeds.set(Source::Screen, Some(pictures.track.clone()));
        put_up(&self.gallery, VIEW, &pictures, move |(width, height)| {
            news.capture(CaptureNews::ScreenOpened {
                turn,
                width,
                height,
            });
        });
        *self.opened.borrow_mut() = Some(Opened {
            turn,
            plan: setup.capture,
            pictures,
            sound,
            has_sound: false,
        });
        Ok(())
    }

    fn follow_sound(&self, opened: &mut Opened, setup: &ScreenSetup) {
        let turn = setup.turn;
        if self.has_sound_ended.replace(false) {
            opened.sound = None;
            if std::mem::take(&mut opened.has_sound) {
                self.feeds.set(Source::ScreenAudio, None);
                self.news.capture(CaptureNews::SoundFailed { turn });
                return;
            }
        }
        if opened.has_sound == setup.has_sound {
            return;
        }
        let Some(sound) = &opened.sound else {
            self.news.capture(CaptureNews::SoundFailed { turn });
            return;
        };
        opened.has_sound = setup.has_sound;
        sound.track.set_enabled(setup.has_sound);
        let track = setup.has_sound.then(|| sound.track.clone());
        self.feeds.set(Source::ScreenAudio, track);
        if setup.has_sound {
            self.news.capture(CaptureNews::SoundOpened { turn });
        }
    }

    fn fail(&self, turn: u32, problem: Problem) {
        self.failed.set(Some(turn));
        self.news
            .capture(CaptureNews::ScreenFailed { turn, problem });
    }

    fn close(&self) {
        self.has_ended.set(false);
        self.has_sound_ended.set(false);
        let Some(opened) = self.opened.take() else {
            return;
        };
        self.feeds.set(Source::Screen, None);
        self.feeds.set(Source::ScreenAudio, None);
        self.gallery.take_down(VIEW, &opened.pictures.track.id());
    }
}

const fn hint(setup: &ScreenSetup) -> &'static str {
    if setup.is_text { "detail" } else { "motion" }
}

fn pictures_of(plan: CapturePlan) -> Value {
    let mut wishes = wishes_of(plan);
    if plan.framerate > LEAST_RATE {
        wishes["frameRate"]["min"] = LEAST_RATE.into();
    }
    wishes
}
