//! Carries out what the app says.

use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

use anyhow::Result;
use parking_lot::Mutex;
use veyvox_audio::{ProcessId, devices::Watcher};
use veyvox_call::engine::{
    CameraSetup, EngineNews, EngineOrder, MicrophoneSetup, Playing, Question, ScreenSetup, Setup,
    View,
};
use veyvox_rtc::{Audience, Links, PictureSink, Remote, Rtc, SoundSink};

use crate::{
    canvas::{Canvas, Looker},
    capture::{CameraKeeper, ScreenKeeper, SoundKeeper, Way},
    clips::{self, Played},
    devices::{self, Asked},
    echo::Echo,
    keeper::Keeper,
    microphone::Mouth,
    news::News,
    room::Room,
    speakers::Mouthpiece,
    voices::Voices,
};

/// Hears and sees the others.
struct Others {
    room: Arc<Room>,
    looker: Looker,
}

impl Audience for Others {
    fn listen(&self, remote: Remote) -> Arc<dyn SoundSink> {
        self.room.listen(remote)
    }

    fn look(&self, remote: Remote) -> Arc<dyn PictureSink> {
        Arc::new(self.looker.look(View {
            user_id: Some(remote.user_id),
            source: remote.source,
        }))
    }
}

/// What only a call needs. WebRTC takes a moment to start, and memory.
struct Call {
    links: Links,
    microphone: Keeper<Option<MicrophoneSetup>>,
    camera: Keeper<Option<CameraSetup>>,
    screen: Keeper<Option<ScreenSetup>>,
    sound: Keeper<Option<u32>>,
}

/// Sounds that are still being read, with how loud they are to be.
type Awaited = Arc<Mutex<HashMap<u32, (u64, u16)>>>;

/// Everything this program has.
pub(crate) struct Engine {
    call: Option<Call>,
    room: Arc<Room>,
    speakers: Arc<Keeper<u32>>,
    canvas: Canvas,
    voices: Arc<Voices>,
    echo: Arc<Echo>,
    is_measured: Arc<AtomicBool>,
    is_inspected: Arc<AtomicBool>,
    awaited: Awaited,
    sounds_ever: u64,
    asked_devices: Asked,
    asked_shareables: Asked,
    /// Tells of new devices as long as it is there.
    _watcher: Option<Watcher>,
    news: News,
    app: ProcessId,
    began: Instant,
}

impl Engine {
    /// Opens nothing yet. What the app plays is not part of what is shared.
    pub(crate) fn new(news: News, app: ProcessId) -> Result<Self> {
        let voices = Arc::new(Voices::new(news.clone()));
        let echo = Arc::new(Echo::default());
        let room = Room::new(Arc::clone(&voices), Arc::clone(&echo), news.clone());
        let room = Arc::new(room);
        let of_speakers = Arc::clone(&room);
        let speakers = Keeper::new("speakers", |bell| Mouthpiece::new(of_speakers, bell))?;
        let speakers = Arc::new(speakers);

        let (of_watcher, tell) = (Arc::clone(&speakers), news.clone());
        let mut changes = 0_u32;
        let watcher = Watcher::new(move |devices| {
            changes = changes.wrapping_add(1);
            of_watcher.want(changes);
            tell.tell(EngineNews::Devices(devices::all(devices.clone())));
        });
        let watcher = watcher
            .inspect_err(|problem| tracing::warn!(%problem, "new devices are not noticed"))
            .ok();

        Ok(Self {
            call: None,
            room,
            speakers,
            canvas: Canvas::new(news.clone())?,
            voices,
            echo,
            is_measured: Arc::default(),
            is_inspected: Arc::default(),
            awaited: Arc::default(),
            sounds_ever: 0,
            asked_devices: Asked::default(),
            asked_shareables: Asked::default(),
            _watcher: watcher,
            news,
            app,
            began: Instant::now(),
        })
    }

    /// Does something. Nothing here waits for a device.
    pub(crate) fn order(&mut self, order: EngineOrder) -> Result<()> {
        match order {
            EngineOrder::Link(link, order) => self.call()?.links.order(link, order),
            EngineOrder::Setup(setup) => self.set(*setup)?,
            // Whoever installs the app is asked by the system when it opens the microphone.
            EngineOrder::Question(Question::Devices | Question::Microphone) => {
                self.asked_devices.answer(&self.news, || {
                    let sounds = veyvox_audio::devices::Devices::list();
                    let sounds = sounds.inspect_err(
                        |problem| tracing::warn!(%problem, "microphones are not known"),
                    );
                    EngineNews::Devices(devices::all(sounds.unwrap_or_default()))
                });
            }
            EngineOrder::Question(Question::Shareables) => {
                self.asked_shareables
                    .answer(&self.news, || EngineNews::Shareables(devices::shareables()));
            }
            EngineOrder::Draw(drawn) => self.canvas.draw(drawn),
            EngineOrder::Measure(is_wanted) => {
                self.is_measured.store(is_wanted, Ordering::Relaxed);
            }
            EngineOrder::Inspect(is_wanted) => {
                self.is_inspected.store(is_wanted, Ordering::Relaxed);
            }
            EngineOrder::Play(playing) => self.play(playing),
            EngineOrder::PlayAt(id, volume) => {
                if let Some((_, awaited)) = self.awaited.lock().get_mut(&id) {
                    *awaited = volume;
                }
                self.room.play_at(id, volume);
            }
            EngineOrder::Hush(id) => {
                if self.awaited.lock().remove(&id).is_some() {
                    self.news.tell(EngineNews::Played {
                        id,
                        was_heard: false,
                    });
                }
                self.room.hush(id);
            }
        }
        Ok(())
    }

    fn set(&mut self, setup: Setup) -> Result<()> {
        self.room.set(setup.speakers);
        self.speakers.bell().ring();

        let is_captured =
            setup.microphone.is_some() || setup.camera.is_some() || setup.screen.is_some();
        if self.call.is_none() && !is_captured {
            return Ok(());
        }
        let call = self.call()?;
        let sound = setup.screen.as_ref().filter(|screen| screen.has_sound);
        call.sound.want(sound.map(|screen| screen.turn));
        call.microphone.want(setup.microphone);
        call.camera.want(setup.camera);
        call.screen.want(setup.screen);
        Ok(())
    }

    /// Starts WebRTC the first time.
    fn call(&mut self) -> Result<&Call> {
        if self.call.is_none() {
            self.call = Some(self.start()?);
        }
        self.call
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("there is no call"))
    }

    fn start(&self) -> Result<Call> {
        let rtc = Rtc::new(veyvox_video::codecs());
        let feeds = rtc.feeds();
        let audience = Others {
            room: Arc::clone(&self.room),
            looker: self.canvas.looker(),
        };
        let way = |feed| Way {
            feed,
            looker: self.canvas.looker(),
            news: self.news.clone(),
            began: self.began,
        };

        let mouth = Mouth {
            feed: feeds.microphone.clone(),
            echo: Arc::clone(&self.echo),
            voices: Arc::clone(&self.voices),
            news: self.news.clone(),
            is_measured: Arc::clone(&self.is_measured),
            open: None,
        };
        let camera = CameraKeeper::new(way(feeds.camera.clone()));
        let screen = ScreenKeeper::new(way(feeds.screen.clone()));
        let sound = SoundKeeper {
            feed: feeds.screen_sound.clone(),
            news: self.news.clone(),
            app: self.app,
            open: None,
        };
        Ok(Call {
            microphone: Keeper::new("microphone", |_| mouth)?,
            camera: Keeper::new("camera", |_| camera)?,
            screen: Keeper::new("screen", |_| screen)?,
            sound: Keeper::new("shared sound", |_| sound)?,
            links: Links::new(
                rtc,
                feeds,
                Arc::new(audience),
                Arc::new(self.news.clone()),
                Arc::clone(&self.is_inspected),
            ),
        })
    }

    fn play(&mut self, mut playing: Playing) {
        self.sounds_ever += 1;
        let (id, number) = (playing.id, self.sounds_ever);
        self.awaited.lock().insert(id, (number, playing.volume));

        let awaited = Arc::clone(&self.awaited);
        let (room, news) = (Arc::clone(&self.room), self.news.clone());
        let speakers = self.speakers.bell();
        tokio::task::spawn_blocking(move || {
            let frames = clips::read(&playing.clip);

            // Until it plays, so that nobody ends it in between.
            let mut awaited = awaited.lock();
            let Some(&(wanted, volume)) = awaited.get(&id) else {
                return;
            };
            if wanted != number {
                return;
            }
            awaited.remove(&id);
            match frames {
                Ok(frames) => {
                    playing.volume = volume;
                    room.play(&playing, Played::new(&playing, frames));
                    speakers.ring();
                }
                Err(error) => {
                    tracing::warn!(%error, "a sound cannot be played");
                    news.tell(EngineNews::Played {
                        id,
                        was_heard: false,
                    });
                }
            }
        });
    }
}
