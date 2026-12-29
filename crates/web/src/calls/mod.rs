//! Calls over the WebRTC of the browser.
//!
//! It does what the program `veyvox-call` does for the app, and is told and says the same:
//! what a call should do is up to `veyvox-call`, the crate. The connections are in [`links`],
//! what is heard in [`sound`] and [`clips`], and what this computer captures in [`microphone`], [`camera`]
//! and [`screen`].

mod camera;
mod capture;
mod clips;
mod devices;
mod gallery;
mod inbox;
mod links;
mod microphone;
mod news;
mod outlet;
mod receiving;
mod screen;
mod sending;
mod sound;
mod speaking;

use std::{cell::RefCell, rc::Rc, time::Duration};

use dioxus::prelude::*;
use tokio::sync::watch;
use veyvox_call::engine::{EngineNews, EngineOrder, Playing, Question, Setup, View};
use veyvox_ui::{Engine, EngineCall, Fit, Wait};
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{Event, HtmlVideoElement, MediaDevices};

use self::{
    camera::Camera, capture::Feeds, clips::Clips, gallery::Gallery, links::Links,
    microphone::Microphone, news::News, outlet::Outlet, screen::Screen, sound::Sound,
    speaking::Voices,
};
use crate::browser::Listener;

/// Everything that carries calls in this page.
pub(crate) struct Calls {
    news: Rc<News>,
    links: Links,
    outlet: Rc<Outlet>,
    sound: Rc<Sound>,
    clips: Rc<Clips>,
    microphone: Rc<Microphone>,
    camera: Rc<Camera>,
    screen: Rc<Screen>,
    gallery: Rc<Gallery>,
    is_busy: watch::Sender<bool>,
    plugs: RefCell<Option<Listener<Event>>>,
}

impl Default for Calls {
    fn default() -> Self {
        let news = Rc::<News>::default();
        let gallery = Rc::new(Gallery::new(Rc::clone(&news)));
        let voices = Rc::new(Voices::new(Rc::clone(&news)));
        let outlet = Rc::<Outlet>::default();
        let sound = Rc::new(Sound::new(Rc::clone(&outlet), Rc::clone(&voices)));
        let feeds = Rc::<Feeds>::default();
        Self {
            links: Links::new(
                Rc::clone(&feeds),
                Rc::clone(&sound),
                Rc::clone(&gallery),
                Rc::clone(&news),
            ),
            microphone: Microphone::begin(
                Rc::clone(&outlet),
                voices,
                Rc::clone(&feeds),
                Rc::clone(&news),
            ),
            camera: Camera::begin(Rc::clone(&feeds), Rc::clone(&gallery), Rc::clone(&news)),
            screen: Screen::begin(feeds, Rc::clone(&gallery), Rc::clone(&news)),
            clips: Rc::new(Clips::new(Rc::clone(&outlet), Rc::clone(&news))),
            outlet,
            sound,
            gallery,
            is_busy: watch::Sender::new(false),
            plugs: RefCell::default(),
            news,
        }
    }
}

impl Calls {
    /// Whether somebody is in a call, now and from now on.
    pub(crate) fn is_busy(&self) -> watch::Receiver<bool> {
        self.is_busy.subscribe()
    }

    fn set(&self, setup: Setup) {
        let is_busy = setup.speakers.is_some();
        self.is_busy
            .send_if_modified(|before| std::mem::replace(before, is_busy) != is_busy);
        self.sound.set(setup.speakers);
        self.microphone.want(setup.microphone);
        self.camera.want(setup.camera);
        self.screen.want(setup.screen);
    }

    /// Tells what there is, now and whenever that changes.
    fn tell_devices(&self) {
        devices::tell(Rc::clone(&self.news));
        let Some(media) = media_devices().filter(|_| self.plugs.borrow().is_none()) else {
            return;
        };
        let (news, outlet) = (Rc::clone(&self.news), Rc::clone(&self.outlet));
        let microphone = Rc::clone(&self.microphone);
        let plugs = Listener::new(&media, "devicechange", move |_: Event| {
            devices::tell(Rc::clone(&news));
            outlet.choose_again();
            let microphone = Rc::clone(&microphone);
            wasm_bindgen_futures::spawn_local(async move { microphone.devices_changed().await });
        });
        *self.plugs.borrow_mut() = plugs.ok();
        devices::follow_leave(&self.news);
    }

    fn play(&self, playing: Playing) {
        // A call decides where it is heard.
        if !*self.is_busy.borrow() {
            self.outlet.set_device(playing.device.clone());
        }
        self.clips.play(playing);
    }
}

impl Engine for Calls {
    fn uptime(&self) -> Duration {
        let performance = web_sys::window().and_then(|window| window.performance());
        Duration::from_secs_f64(performance.map_or(0.0, |it| it.now()) / 1000.0)
    }

    fn order(&self, order: EngineOrder) {
        match order {
            EngineOrder::Link(link, order) => self.links.order(link, order),
            EngineOrder::Setup(setup) => self.set(*setup),
            EngineOrder::Question(Question::Devices) => self.tell_devices(),
            EngineOrder::Question(Question::Microphone) => {
                devices::ask_for_microphone(Rc::clone(&self.news));
            }
            // The browser asks the person itself.
            EngineOrder::Question(Question::Shareables) => {
                self.news.tell(EngineNews::Shareables(Vec::new()));
            }
            // It draws what is on the page, and nothing else.
            EngineOrder::Draw(_) => {}
            EngineOrder::Measure(is_wanted) => self.microphone.measure(is_wanted),
            EngineOrder::Inspect(is_wanted) => self.links.inspect(is_wanted),
            EngineOrder::Play(playing) => self.play(playing),
            EngineOrder::PlayAt(id, volume) => self.clips.play_at(id, volume),
            EngineOrder::Hush(id) => self.clips.hush(id),
        }
    }

    fn next(&self) -> Wait<EngineCall> {
        let news = Rc::clone(&self.news);
        Box::pin(async move { EngineCall::Said(news.next().await) })
    }

    fn pictures(&self, view: View, fit: Fit, is_mirrored: bool) -> Element {
        let gallery = Rc::clone(&self.gallery);
        rsx! {
            Film { key: "{view:?}", gallery, view, fit, is_mirrored }
        }
    }
}

#[derive(Props, Clone)]
struct FilmProps {
    gallery: Rc<Gallery>,
    view: View,
    fit: Fit,
    is_mirrored: bool,
}

impl PartialEq for FilmProps {
    fn eq(&self, other: &Self) -> bool {
        // There is one gallery.
        self.view == other.view && self.fit == other.fit && self.is_mirrored == other.is_mirrored
    }
}

/// Pictures as large as what they are in.
#[expect(non_snake_case, clippy::needless_pass_by_value, reason = "a component")]
fn Film(props: FilmProps) -> Element {
    let place = use_hook(|| props.gallery.new_place());
    let view = props.view;
    let of_drop = Rc::clone(&props.gallery);
    use_drop(move || of_drop.unhang(view, place));

    let gallery = Rc::clone(&props.gallery);
    let fit = match props.fit {
        Fit::Whole => "contain",
        Fit::Filled => "cover",
    };
    let side = if props.is_mirrored { -1 } else { 1 };
    rsx! {
        video {
            // What is pressed is what they are in.
            style: "display:block;width:100%;height:100%;object-fit:{fit};transform:scaleX({side});pointer-events:none",
            "playsinline": "true",
            onmounted: move |event| {
                if let Some(video) = event.downcast::<web_sys::Element>().and_then(|it| it.dyn_ref::<HtmlVideoElement>()) {
                    gallery.hang(view, place, video.clone());
                }
            },
        }
    }
}

/// What opens devices. Browsers have it only for pages that came over HTTPS, or from the
/// same computer.
fn media_devices() -> Option<MediaDevices> {
    let navigator = web_sys::window()?.navigator();
    let has = web_sys::js_sys::Reflect::get(&navigator, &JsValue::from("mediaDevices"));
    has.ok()?.dyn_into().ok()
}
