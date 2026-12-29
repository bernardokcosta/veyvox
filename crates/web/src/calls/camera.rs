//! The own camera.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use serde_json::{Value, json};
use veyvox_call::{
    engine::{CameraSetup, CaptureNews, Problem, Side, View},
    quality::CapturePlan,
};
use veyvox_client::time::sleep;
use veyvox_protocol::media::Source;
use wasm_bindgen::JsValue;

use super::{
    capture::{Captured, Feeds, first, open_device, problem_of, why_ended, wishes_of},
    devices,
    gallery::Gallery,
    inbox::Inbox,
    news::News,
};
use crate::found::main_lens;

const VIEW: View = View {
    user_id: None,
    source: Source::Camera,
};
/// Phones give a camera back a moment after it was closed.
const GIVEN_BACK_AFTER: Duration = Duration::from_millis(400);
/// What every camera can, also those that do not keep to what they say they can.
const MODEST: CapturePlan = CapturePlan {
    size: Some((640, 480)),
    framerate: 30,
};
/// A browser that shows nothing yet at least says how large it will be.
const SHOWS_WITHIN: Duration = Duration::from_millis(1500);

struct Opened {
    turn: u32,
    device: Option<String>,
    plan: CapturePlan,
    /// `None` if it could not be opened. Only another turn tries again.
    captured: Option<Captured>,
}

/// Opens the camera, and closes it.
pub(super) struct Camera {
    inbox: Rc<Inbox<Option<CameraSetup>>>,
    feeds: Rc<Feeds>,
    gallery: Rc<Gallery>,
    news: Rc<News>,
    opened: RefCell<Option<Opened>>,
    has_ended: Rc<Cell<bool>>,
}

impl Camera {
    pub(super) fn begin(feeds: Rc<Feeds>, gallery: Rc<Gallery>, news: Rc<News>) -> Rc<Self> {
        let camera = Rc::new(Self {
            inbox: Rc::new(Inbox::new()),
            feeds,
            gallery,
            news,
            opened: RefCell::default(),
            has_ended: Rc::default(),
        });
        let worker = Rc::clone(&camera);
        wasm_bindgen_futures::spawn_local(async move {
            loop {
                let wanted = worker.inbox.next().await;
                worker.follow(wanted).await;
            }
        });
        camera
    }

    pub(super) fn want(&self, setup: Option<CameraSetup>) {
        self.inbox.put(setup);
    }

    async fn follow(&self, wanted: Option<CameraSetup>) {
        let Some(setup) = wanted else {
            self.close();
            return;
        };
        let opened = self.opened.take();
        let is_same = |it: &Opened| it.turn == setup.turn && it.device == setup.device;
        match opened {
            Some(opened) if is_same(&opened) => self.go_on(opened, &setup).await,
            before => self.open(before, &setup).await,
        }
    }

    async fn go_on(&self, mut opened: Opened, setup: &CameraSetup) {
        let Some(captured) = &opened.captured else {
            *self.opened.borrow_mut() = Some(opened);
            return;
        };
        if self.has_ended.replace(false) {
            let problem = why_ended("camera").await;
            *self.opened.borrow_mut() = Some(opened);
            self.fail(setup, problem);
            return;
        }
        if opened.plan != setup.capture {
            opened.plan = setup.capture;
            // Asking again for the same makes some cameras blink.
            captured.apply(&wishes_of(setup.capture)).await;
        }
        *self.opened.borrow_mut() = Some(opened);
    }

    /// `before` is what was open until now. The others see it until there is something else.
    async fn open(&self, before: Option<Opened>, setup: &CameraSetup) {
        self.has_ended.set(false);
        let captured = if side_of(setup.device.as_deref()).is_some() {
            // Phones open one camera at a time.
            drop(before);
            match self.capture(setup, setup.capture).await {
                Err(error) if is_final(problem_of(&error)) => Err(error),
                Err(error) => {
                    tracing::warn!(?error, "the camera is tried once more");
                    sleep(GIVEN_BACK_AFTER).await;
                    self.capture(setup, MODEST).await
                }
                captured => captured,
            }
        } else {
            match self.capture(setup, setup.capture).await {
                Err(error) if before.is_some() && !is_final(problem_of(&error)) => {
                    // Some webcams are in the way of each other.
                    tracing::warn!(?error, "the camera before is closed first");
                    drop(before);
                    self.capture(setup, setup.capture).await
                }
                captured => {
                    drop(before);
                    captured
                }
            }
        };

        match captured {
            Ok(captured) => self.opened(setup, captured),
            Err(error) => {
                tracing::warn!(?error, "the camera cannot be opened");
                self.fail(setup, problem_of(&error));
            }
        }
    }

    async fn capture(&self, setup: &CameraSetup, plan: CapturePlan) -> Result<Captured, JsValue> {
        let mut wishes = wishes_of(plan);
        choose(&mut wishes, setup.device.as_deref(), plan == MODEST).await;
        let stream = open_device(&json!({ "video": wishes })).await?;
        let track = first(&stream.get_video_tracks()).ok_or("a capture without a picture")?;
        let (has_ended, inbox) = (Rc::clone(&self.has_ended), Rc::clone(&self.inbox));
        let captured = Captured::new(track, move || {
            has_ended.set(true);
            inbox.again();
        });
        // In a face, movement matters more than detail.
        captured.set_hint("motion");
        Ok(captured)
    }

    fn opened(&self, setup: &CameraSetup, captured: Captured) {
        let turn = setup.turn;
        self.feeds.set(Source::Camera, Some(captured.track.clone()));
        let opened = {
            let news = Rc::clone(&self.news);
            move |(width, height)| {
                news.capture(CaptureNews::CameraOpened {
                    turn,
                    width,
                    height,
                });
            }
        };
        put_up(&self.gallery, VIEW, &captured, opened);
        *self.opened.borrow_mut() = Some(Opened {
            turn,
            device: setup.device.clone(),
            plan: setup.capture,
            captured: Some(captured),
        });
        // Now the browser says what they are called.
        devices::tell(Rc::clone(&self.news));
    }

    fn fail(&self, setup: &CameraSetup, problem: Problem) {
        self.close();
        *self.opened.borrow_mut() = Some(Opened {
            turn: setup.turn,
            device: setup.device.clone(),
            plan: setup.capture,
            captured: None,
        });
        self.news.capture(CaptureNews::CameraFailed {
            turn: setup.turn,
            problem,
        });
    }

    fn close(&self) {
        self.has_ended.set(false);
        let opened = self.opened.borrow_mut().take();
        self.feeds.set(Source::Camera, None);
        if let Some(captured) = opened.as_ref().and_then(|it| it.captured.as_ref()) {
            self.gallery.take_down(VIEW, &captured.track.id());
        }
        drop(opened);
    }
}

/// Shows what is captured, and tells its size: as soon as there is a picture, or as soon as
/// the browser does not bring one in time, as in a tab nobody looks at.
pub(super) fn put_up(
    gallery: &Gallery,
    view: View,
    captured: &Captured,
    opened: impl Fn((u32, u32)) + 'static,
) {
    let opened = Rc::new(opened);
    let was_told = Rc::new(Cell::new(false));
    let on_size = {
        let (opened, was_told) = (Rc::clone(&opened), Rc::clone(&was_told));
        move |width, height| {
            was_told.set(true);
            opened((width, height));
        }
    };
    if let Err(error) = gallery.put_up(view, &captured.track, Some(Rc::new(on_size))) {
        tracing::warn!(?error, "what is captured is not shown");
    }
    let size = captured.size();
    wasm_bindgen_futures::spawn_local(async move {
        sleep(SHOWS_WITHIN).await;
        if let Some(size) = size.filter(|_| !was_told.get()) {
            opened(size);
        }
    });
}

/// Whether trying again changes nothing.
const fn is_final(problem: Problem) -> bool {
    matches!(problem, Problem::Denied | Problem::Missing)
}

/// The side to film, where cameras are chosen by it: without a choice, whoever holds the
/// phone.
fn side_of(device: Option<&str>) -> Option<Side> {
    let chosen = device.and_then(Side::of);
    chosen.or_else(|| devices::picks_sides().then_some(Side::Front))
}

async fn choose(wishes: &mut Value, device: Option<&str>, is_modest: bool) {
    let Some(side) = side_of(device) else {
        if let Some(device) = device {
            wishes["deviceId"] = json!({ "exact": device });
        }
        return;
    };
    wishes["facingMode"] = json!({ "ideal": side.id() });
    if !is_modest && let Some(lens) = main_lens(&devices::found().await.unwrap_or_default(), side) {
        wishes["deviceId"] = json!({ "ideal": lens });
    }
}
