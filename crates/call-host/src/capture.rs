//! The camera, the shared screen, and the sound that goes with it.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use veyvox_audio::{Loopback, PIECE, ProcessId};
use veyvox_call::{
    engine::{CameraSetup, CaptureNews, EngineNews, ScreenSetup, View},
    quality::CapturePlan,
};
use veyvox_protocol::media::Source;
use veyvox_rtc::{Hint, PictureFeed, PictureSink as _, SoundFeed};
use veyvox_video::{Camera, Picture, Plan, Screen, Size};

use crate::{
    canvas::Looker,
    devices::{picture_problem, sound_problem},
    keeper::Device,
    news::News,
    samples::to_whole,
};

fn plan_of(plan: CapturePlan) -> Plan {
    Plan {
        most: plan.size.map(|(width, height)| Size::new(width, height)),
        rate: plan.framerate,
    }
}

/// Where pictures of this client go: to the others, and to the own window.
#[derive(Clone)]
pub(crate) struct Way {
    pub(crate) feed: PictureFeed,
    pub(crate) looker: Looker,
    pub(crate) news: News,
    /// When this program began. WebRTC wants one clock for everything.
    pub(crate) began: Instant,
}

impl Way {
    /// What takes the pictures of a capture. Says how large they are whenever that changes.
    fn see(
        &self,
        source: Source,
        opened: impl Fn(Size) -> CaptureNews + Send + 'static,
    ) -> impl FnMut(Arc<dyn Picture>, Instant) + Send + 'static {
        let own = self.looker.look(View {
            user_id: None,
            source,
        });
        let way = self.clone();
        let mut last = None;
        move |picture, captured| {
            let size = picture.size();
            if last.replace(size) != Some(size) {
                way.news.tell(EngineNews::Capture(opened(size)));
            }
            own.picture(Arc::clone(&picture));
            // Nothing is not a time.
            let time = captured.saturating_duration_since(way.began).as_micros() + 1;
            way.feed
                .push(&picture, i64::try_from(time).unwrap_or(i64::MAX));
        }
    }
}

struct OpenCamera {
    turn: u32,
    device: Option<String>,
    plan: Plan,
    /// `None` if it could not be opened. Only another turn tries again.
    camera: Option<Camera>,
}

impl OpenCamera {
    fn fits(&self, setup: &CameraSetup) -> bool {
        self.turn == setup.turn
            && self.device == setup.device
            && (self.camera.is_none() || !is_more(plan_of(setup.capture), self.plan))
    }
}

/// Whether a camera that was opened for one plan is not enough for another.
fn is_more(wanted: Plan, opened: Plan) -> bool {
    let is_larger = match (wanted.most, opened.most) {
        (_, None) => false,
        (None, Some(_)) => true,
        (Some(wanted), Some(opened)) => {
            wanted.width > opened.width || wanted.height > opened.height
        }
    };
    is_larger || wanted.rate > opened.rate
}

/// Opens the camera, and closes it.
pub(crate) struct CameraKeeper {
    way: Way,
    open: Option<OpenCamera>,
}

impl CameraKeeper {
    pub(crate) const fn new(way: Way) -> Self {
        Self { way, open: None }
    }

    fn open(&self, setup: &CameraSetup) -> OpenCamera {
        let turn = setup.turn;
        let plan = plan_of(setup.capture);
        let failed = move |problem| {
            EngineNews::Capture(CaptureNews::CameraFailed {
                turn,
                problem: picture_problem(problem),
            })
        };
        let news = self.way.news.clone();
        self.way.feed.set_hint(Hint::Movement);
        let camera = Camera::open(
            setup.device.as_deref(),
            plan,
            self.way
                .see(Source::Camera, move |size| CaptureNews::CameraOpened {
                    turn,
                    width: size.width,
                    height: size.height,
                }),
            move |problem| news.tell(failed(problem)),
        );
        if let Err(problem) = &camera {
            self.way.news.tell(failed(*problem));
        }
        OpenCamera {
            turn,
            device: setup.device.clone(),
            plan,
            camera: camera.ok(),
        }
    }
}

impl Device for CameraKeeper {
    type Wanted = Option<CameraSetup>;

    fn follow(&mut self, wanted: &Self::Wanted) -> Option<Duration> {
        let Some(setup) = wanted else {
            self.open = None;
            return None;
        };
        if let Some(open) = self.open.as_ref().filter(|open| open.fits(setup)) {
            if let Some(camera) = &open.camera {
                camera.set(plan_of(setup.capture));
            }
        } else {
            // Most cameras cannot be opened twice.
            self.open = None;
            self.open = Some(self.open(setup));
        }
        None
    }
}

struct OpenScreen {
    turn: u32,
    shown: Option<String>,
    is_sdr: bool,
    /// `None` if it could not be captured. Only another turn tries again.
    screen: Option<Screen>,
}

/// Captures what is shared.
pub(crate) struct ScreenKeeper {
    way: Way,
    open: Option<OpenScreen>,
}

impl ScreenKeeper {
    pub(crate) const fn new(way: Way) -> Self {
        Self { way, open: None }
    }

    fn open(&self, setup: &ScreenSetup) -> OpenScreen {
        let turn = setup.turn;
        let failed = move |problem| {
            EngineNews::Capture(CaptureNews::ScreenFailed {
                turn,
                problem: picture_problem(problem),
            })
        };
        let news = self.way.news.clone();
        let screen = Screen::open(
            veyvox_video::ScreenSetup {
                source: setup.shown.clone(),
                plan: plan_of(setup.capture),
                is_sdr: setup.is_sdr,
            },
            self.way
                .see(Source::Screen, move |size| CaptureNews::ScreenOpened {
                    turn,
                    width: size.width,
                    height: size.height,
                }),
            move |problem| news.tell(failed(problem)),
        );
        if let Err(problem) = &screen {
            self.way.news.tell(failed(*problem));
        }
        OpenScreen {
            turn,
            shown: setup.shown.clone(),
            is_sdr: setup.is_sdr,
            screen: screen.ok(),
        }
    }
}

impl Device for ScreenKeeper {
    type Wanted = Option<ScreenSetup>;

    fn follow(&mut self, wanted: &Self::Wanted) -> Option<Duration> {
        let Some(setup) = wanted else {
            self.open = None;
            return None;
        };
        self.way.feed.set_hint(if setup.is_text {
            Hint::Text
        } else {
            Hint::Movement
        });
        let fits = |open: &OpenScreen| {
            open.turn == setup.turn && open.shown == setup.shown && open.is_sdr == setup.is_sdr
        };
        if let Some(open) = self.open.as_ref().filter(|open| fits(open)) {
            if let Some(screen) = &open.screen {
                screen.set(plan_of(setup.capture));
            }
        } else {
            self.open = None;
            self.open = Some(self.open(setup));
        }
        None
    }
}

/// Captures what is heard on this computer.
pub(crate) struct SoundKeeper {
    pub(crate) feed: SoundFeed,
    pub(crate) news: News,
    /// Whose sound is left out.
    pub(crate) app: ProcessId,
    pub(crate) open: Option<(u32, Option<Loopback>)>,
}

impl SoundKeeper {
    fn open(&self, turn: u32) -> Option<Loopback> {
        let failed = move |problem| {
            let problem = sound_problem(problem);
            tracing::info!(?problem, "the sound of this computer is not shared");
            EngineNews::Capture(CaptureNews::SoundFailed { turn })
        };
        let (feed, news) = (self.feed.clone(), self.news.clone());
        let loopback = Loopback::open(
            self.app,
            move |piece| {
                let mut whole = [0; 2 * PIECE];
                to_whole(piece, &mut whole);
                feed.push(&whole);
            },
            move |problem| news.tell(failed(problem)),
        );
        self.news.tell(match &loopback {
            Ok(_) => EngineNews::Capture(CaptureNews::SoundOpened { turn }),
            Err(problem) => failed(*problem),
        });
        loopback.ok()
    }
}

impl Device for SoundKeeper {
    /// The turn of the screen it belongs to.
    type Wanted = Option<u32>;

    fn follow(&mut self, wanted: &Self::Wanted) -> Option<Duration> {
        let Some(turn) = *wanted else {
            self.open = None;
            return None;
        };
        if self.open.as_ref().is_none_or(|(open, _)| *open != turn) {
            self.open = None;
            self.open = Some((turn, self.open(turn)));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const HD: Option<(u32, u32)> = Some((1280, 720));
    const FULL_HD: Option<(u32, u32)> = Some((1920, 1080));

    #[rstest]
    #[case::the_same(HD, 30, false)]
    #[case::smaller(Some((640, 360)), 30, false)]
    #[case::slower(HD, 15, false)]
    #[case::larger(FULL_HD, 30, true)]
    #[case::faster(HD, 60, true)]
    #[case::as_large_as_it_can(None, 30, true)]
    fn a_camera_is_opened_again_only_for_more(
        #[case] size: Option<(u32, u32)>,
        #[case] framerate: u32,
        #[case] is_needed: bool,
    ) {
        let plan = |size, framerate| plan_of(CapturePlan { size, framerate });
        assert_eq!(is_more(plan(size, framerate), plan(HD, 30)), is_needed);
        assert!(!is_more(plan(size, 30), plan(None, 30)));
    }
}
