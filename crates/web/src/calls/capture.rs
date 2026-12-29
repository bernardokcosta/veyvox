//! What this computer captures, and why it cannot.

use std::{cell::RefCell, collections::HashMap};

use serde_json::{Value, json};
use veyvox_call::{engine::Problem, quality::CapturePlan};
use veyvox_protocol::media::Source;
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{
    MediaStream, MediaStreamTrack,
    js_sys::{Array, Function, Reflect},
};

use super::{links::object, media_devices};
use crate::{
    browser::{Listener, done},
    found::problem_named,
};

type Follower = Box<dyn Fn(Source)>;

/// Everything this client can send at the moment.
#[derive(Default)]
pub(super) struct Feeds {
    tracks: RefCell<HashMap<Source, MediaStreamTrack>>,
    follower: RefCell<Option<Follower>>,
}

impl Feeds {
    pub(super) fn track(&self, source: Source) -> Option<MediaStreamTrack> {
        self.tracks.borrow().get(&source).cloned()
    }

    /// From now on there is another one, or none. Whoever sends the one before goes on with
    /// this one.
    pub(super) fn set(&self, source: Source, track: Option<MediaStreamTrack>) {
        let is_new = track.is_some();
        let mut tracks = self.tracks.borrow_mut();
        match track {
            Some(track) => tracks.insert(source, track),
            None => tracks.remove(&source),
        };
        drop(tracks);
        if is_new && let Some(follower) = &*self.follower.borrow() {
            follower(source);
        }
    }

    /// Who hears of another track.
    pub(super) fn follow(&self, follower: impl Fn(Source) + 'static) {
        *self.follower.borrow_mut() = Some(Box::new(follower));
    }
}

/// Something that is captured, until this is dropped.
pub(super) struct Captured {
    pub(super) track: MediaStreamTrack,
    _ended: Option<Listener<web_sys::Event>>,
}

impl Captured {
    /// `ended` is called when it ends without anybody here wanting that.
    pub(super) fn new(track: MediaStreamTrack, mut ended: impl FnMut() + 'static) -> Self {
        let listener = Listener::new(&track, "ended", move |_: web_sys::Event| ended());
        Self {
            track,
            _ended: listener.ok(),
        }
    }

    /// What a picture is about, so that the encoder knows what may suffer.
    pub(super) fn set_hint(&self, hint: &str) {
        let _ = Reflect::set(&self.track, &"contentHint".into(), &hint.into());
    }

    /// Asks for something else of what is captured. What cannot be done stays as it is.
    pub(super) async fn apply(&self, wishes: &Value) {
        let wishes = object(wishes);
        let applied = self
            .track
            .apply_constraints_with_constraints(wishes.unchecked_ref());
        let applied = match applied {
            Ok(applied) => done(applied).await,
            Err(error) => Err(error),
        };
        if let Err(error) = applied {
            tracing::warn!(?error, "a capture stays as it is");
        }
    }

    /// The width and height it says, if it does.
    pub(super) fn size(&self) -> Option<(u32, u32)> {
        let about = self.track.get_settings();
        let number = |name: &str| {
            let number = Reflect::get(&about, &name.into()).ok()?.as_f64()?;
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "no picture is so large, and none less than nothing"
            )]
            Some(number as u32).filter(|number| *number > 0)
        };
        Some((number("width")?, number("height")?))
    }
}

impl Drop for Captured {
    fn drop(&mut self) {
        self.track.stop();
    }
}

/// The size and rate of a plan, as wishes of a browser.
pub(super) fn wishes_of(plan: CapturePlan) -> Value {
    let mut wishes = json!({ "frameRate": { "ideal": plan.framerate } });
    if let Some((width, height)) = plan.size {
        wishes["width"] = json!({ "ideal": width });
        wishes["height"] = json!({ "ideal": height });
    }
    wishes
}

/// Opens a microphone or a camera: `getUserMedia`.
pub(super) async fn open_device(wishes: &Value) -> Result<MediaStream, JsValue> {
    ask("getUserMedia", wishes).await
}

/// Lets somebody choose what to share: `getDisplayMedia`.
pub(super) async fn open_screen(wishes: &Value) -> Result<MediaStream, JsValue> {
    ask("getDisplayMedia", wishes).await
}

async fn ask(what: &str, wishes: &Value) -> Result<MediaStream, JsValue> {
    let media = media_devices().ok_or_else(missing)?;
    // Phones cannot share a screen from a page.
    let ask: Function = Reflect::get(&media, &what.into())?
        .dyn_into()
        .map_err(|_| missing())?;
    let answer = ask.call1(&media, &object(wishes))?.dyn_into()?;
    done(answer).await?.dyn_into()
}

fn missing() -> JsValue {
    let error = web_sys::js_sys::Error::new("this page has no such devices");
    error.set_name("NotFoundError");
    error.into()
}

/// Why a browser does not open a device.
pub(super) fn problem_of(error: &JsValue) -> Problem {
    let name = Reflect::get(error, &"name".into()).ok();
    let name = name.and_then(|name| name.as_string()).unwrap_or_default();
    problem_named(&name)
}

/// The only track of a kind that a capture has.
pub(super) fn first(tracks: &Array) -> Option<MediaStreamTrack> {
    tracks.get(0).dyn_into().ok()
}

/// Why a device that was open ended: somebody took the permission back, or it was unplugged.
pub(super) async fn why_ended(device: &str) -> Problem {
    let state = async {
        let permissions = web_sys::window()?.navigator().permissions().ok()?;
        let question = object(&json!({ "name": device }));
        let asked = permissions.query(question.unchecked_ref()).ok()?;
        let state = Reflect::get(&done(asked).await.ok()?, &"state".into()).ok()?;
        state.as_string()
    };
    match state.await.as_deref() {
        Some("denied" | "prompt") => Problem::Denied,
        _ => Problem::Missing,
    }
}
