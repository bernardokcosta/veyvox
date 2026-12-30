//! What can be chosen on this computer.

use std::rc::Rc;

use serde_json::json;
use veyvox_call::engine::{Devices, EngineNews, Leave, SpeakersBy};
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{
    Event, MediaDeviceInfo, MediaStreamTrack, PermissionState, PermissionStatus,
    js_sys::{Array, Reflect},
};

use super::{capture, links::object, media_devices, news::News};
use crate::{
    browser::{Listener, done},
    found::{Found, has_sides, sorted},
};

/// What browsers call the two things that somebody has to allow.
const MICROPHONE: &str = "microphone";
const CAMERA: &str = "camera";

/// Tells what there is as soon as the browser says it.
pub(super) fn tell(news: Rc<News>) {
    wasm_bindgen_futures::spawn_local(async move {
        let devices = list().await.unwrap_or_else(|error| {
            tracing::warn!(?error, "the devices are not known");
            sorted(&[], picks_sides())
        });
        news.tell(EngineNews::Devices(devices));
    });
}

/// What there is, where it can be chosen.
pub(super) async fn list() -> Result<Devices, JsValue> {
    let found = found().await?;
    let mut devices = sorted(&found, picks_sides());
    devices.shares_screen = Some(shares_screen());
    devices.speakers_by = speakers_by();
    devices.microphone_leave = leave(MICROPHONE, &found, "audioinput").await;
    devices.camera_leave = leave(CAMERA, &found, "videoinput").await;
    Ok(devices)
}

/// Whether the person lets this page use something. Nothing is opened to find out.
async fn leave(name: &str, found: &[Found], kind: &str) -> Leave {
    match status(name).await.map(|it| it.state()) {
        Ok(PermissionState::Granted) => Leave::Given,
        Ok(PermissionState::Denied) => Leave::Refused,
        // Some browsers forget to say it, but only name what may be used.
        _ if found
            .iter()
            .any(|it| it.kind == kind && !it.name.is_empty()) =>
        {
            Leave::Given
        }
        // One that cannot tell asks when it is opened.
        _ => Leave::Unasked,
    }
}

async fn status(name: &str) -> Result<PermissionStatus, JsValue> {
    let window = web_sys::window().ok_or(JsValue::UNDEFINED)?;
    let permissions = window.navigator().permissions()?;
    let wanted = object(&json!({ "name": name }));
    done(permissions.query(&wanted.into())?).await?.dyn_into()
}

/// Tells what there is again when somebody changes their mind in the settings of the browser.
pub(super) fn follow_leave(news: &Rc<News>) {
    for name in [MICROPHONE, CAMERA] {
        let news = Rc::clone(news);
        wasm_bindgen_futures::spawn_local(async move {
            let Ok(status) = status(name).await else {
                return;
            };
            let changed = Listener::new(&status, "change", move |_: Event| tell(Rc::clone(&news)));
            // It is there for as long as the page is.
            std::mem::forget(changed);
        });
    }
}

/// Lets the browser ask the person. The microphone is closed at once.
pub(super) fn ask_for_microphone(news: Rc<News>) {
    wasm_bindgen_futures::spawn_local(async move {
        match capture::open_device(&json!({ "audio": true })).await {
            Ok(stream) => {
                let tracks = stream.get_tracks();
                for track in tracks
                    .iter()
                    .filter_map(|it| it.dyn_into::<MediaStreamTrack>().ok())
                {
                    track.stop();
                }
            }
            Err(error) => tracing::info!(?error, "the microphone may not be used"),
        }
        tell(news);
    });
}

fn speakers_by() -> SpeakersBy {
    let can = |of: &str| {
        let class = Reflect::get(&web_sys::js_sys::global(), &of.into());
        let methods = class.and_then(|it| Reflect::get(&it, &"prototype".into()));
        methods.is_ok_and(|it| {
            it.is_object() && Reflect::has(&it, &"setSinkId".into()).unwrap_or_default()
        })
    };
    if can("AudioContext") {
        SpeakersBy::Person
    } else if can("HTMLMediaElement") {
        SpeakersBy::System
    } else {
        SpeakersBy::SystemAlone
    }
}

/// Whether somebody chooses the camera by the side of the phone it is on.
pub(super) fn picks_sides() -> bool {
    web_sys::window().is_some_and(|window| {
        let navigator = window.navigator();
        let agent = navigator.user_agent().unwrap_or_default();
        has_sides(&agent, navigator.max_touch_points())
    })
}

/// No browser of a phone can.
fn shares_screen() -> bool {
    media_devices()
        .is_some_and(|media| Reflect::has(&media, &"getDisplayMedia".into()).unwrap_or_default())
}

/// What there is, as the browser lists it.
pub(super) async fn found() -> Result<Vec<Found>, JsValue> {
    let Some(media) = media_devices() else {
        return Ok(Vec::new());
    };
    let all: Array = done(media.enumerate_devices()?).await?.dyn_into()?;
    let all = all
        .iter()
        .filter_map(|it| it.dyn_into::<MediaDeviceInfo>().ok());
    let found = all.map(|it| Found {
        kind: JsValue::from(it.kind()).as_string().unwrap_or_default(),
        id: it.device_id(),
        name: it.label(),
        group: it.group_id(),
    });
    Ok(found.collect())
}
