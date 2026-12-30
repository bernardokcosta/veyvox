//! Films and songs, which the browser plays itself.
//!
//! Every film is one element for as long as it is open. It goes along when another part of
//! the page shows it, so it plays on when it gets the whole screen.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use dioxus::prelude::*;
use veyvox_call::{
    engine::Place,
    player::{FilmFacts, FilmId, FilmSource, PlayerNews, PlayerOrder},
};
use veyvox_ui::{Films, Wait};
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{HtmlVideoElement, js_sys::Reflect};

use crate::{
    browser::{Listener, done},
    moment::{Element as Said, millis, moment},
    queue::Queue,
};

/// The events after which something about a film may have changed.
const EVENTS: [&str; 14] = [
    "loadedmetadata",
    "loadeddata",
    "durationchange",
    "resize",
    "play",
    "playing",
    "pause",
    "waiting",
    "timeupdate",
    "progress",
    "seeking",
    "seeked",
    "ended",
    "error",
];
/// There is a picture (`HAVE_CURRENT_DATA`).
const HAS_PICTURE: u16 = 2;

type News = Rc<Queue<PlayerNews>>;

struct Open {
    video: HtmlVideoElement,
    /// Whether somebody wants it to play.
    is_wanted: bool,
    /// What was told last.
    facts: Option<FilmFacts>,
    is_seen: bool,
    _events: Vec<Listener<web_sys::Event>>,
}

impl Drop for Open {
    fn drop(&mut self) {
        // Without an address nothing is loaded any more.
        let _ = self.video.pause();
        let _ = self.video.remove_attribute("src");
        self.video.load();
        self.video.remove();
    }
}

/// Every film that is open.
#[derive(Clone, Default)]
pub(crate) struct Cinema {
    films: Rc<RefCell<HashMap<FilmId, Open>>>,
    news: News,
}

impl PartialEq for Cinema {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.films, &other.films)
    }
}

impl Cinema {
    fn open(&self, id: FilmId, source: FilmSource) -> Result<(), JsValue> {
        let document = web_sys::window().and_then(|window| window.document());
        let document = document.ok_or("there is no page")?;
        let video: HtmlVideoElement = document.create_element("video")?.unchecked_into();
        video.set_attribute("playsinline", "true")?;
        // What is pressed is what it is in, and that has buttons of its own.
        let style = "display:block;width:100%;height:100%;object-fit:contain;pointer-events:none";
        video.set_attribute("style", style)?;
        video.set_preload("metadata");
        let mut events = Vec::with_capacity(EVENTS.len());
        for event in EVENTS {
            let cinema = self.clone();
            events.push(Listener::new(
                &video,
                event,
                move |event: web_sys::Event| {
                    cinema.hear(id, &event.type_());
                },
            )?);
        }
        let (FilmSource::Server(address) | FilmSource::Outside(address)) = source;
        video.set_src(&address);
        let open = Open {
            video,
            is_wanted: false,
            facts: None,
            is_seen: false,
            _events: events,
        };
        self.films.borrow_mut().insert(id, open);
        Ok(())
    }

    /// The element of a film. It is not asked for anything while the films are borrowed,
    /// because some answers come at once as events.
    fn video(&self, id: FilmId) -> Option<HtmlVideoElement> {
        self.films.borrow().get(&id).map(|open| open.video.clone())
    }

    fn want(&self, id: FilmId, is_wanted: bool) {
        if let Some(open) = self.films.borrow_mut().get_mut(&id) {
            open.is_wanted = is_wanted;
        }
    }

    fn play(&self, id: FilmId) {
        let Some(video) = self.video(id) else {
            return;
        };
        self.want(id, true);
        let Ok(plays) = video.play() else {
            return;
        };
        let cinema = self.clone();
        wasm_bindgen_futures::spawn_local(async move {
            // It says no when it is paused at once, and to a page that nobody touched yet.
            if done(plays).await.is_err() && video.paused() {
                cinema.tell_moment(id, &video);
            }
        });
    }

    /// Shows a film in a part of the page, and nowhere else any more.
    fn hang(&self, id: FilmId, place: &web_sys::Element) {
        let Some(video) = self.video(id) else {
            return;
        };
        if place.append_child(&video).is_err() {
            return;
        }
        let is_wanted = self.films.borrow().get(&id).is_some_and(|it| it.is_wanted);
        // It pauses when what it was in goes.
        if is_wanted && video.paused() && !video.ended() {
            self.play(id);
        }
    }

    fn hear(&self, id: FilmId, event: &str) {
        let Some(video) = self.video(id) else {
            return;
        };
        match event {
            "error" => {
                self.films.borrow_mut().remove(&id);
                self.news.tell(PlayerNews::Failed(id));
                return;
            }
            "loadedmetadata" | "durationchange" | "resize" => self.tell_facts(id, &video),
            "pause" if video.paused() => {
                if !video.is_connected() && video.video_width() > 0 {
                    // It is on its way to another part of the page.
                    return;
                }
                self.want(id, false);
            }
            _ => {}
        }
        if video.ready_state() >= HAS_PICTURE {
            self.tell_seen(id, &video);
        }
        self.tell_moment(id, &video);
    }

    fn tell_facts(&self, id: FilmId, video: &HtmlVideoElement) {
        let size = (video.video_width(), video.video_height());
        let facts = FilmFacts {
            length_ms: millis(video.duration()),
            size: (size.0 > 0 && size.1 > 0).then_some(size),
            has_sound: has_sound(video),
        };
        if let Some(open) = self.films.borrow_mut().get_mut(&id)
            && open.facts.replace(facts) != Some(facts)
        {
            self.news.tell(PlayerNews::Opened(id, facts));
        }
    }

    fn tell_seen(&self, id: FilmId, video: &HtmlVideoElement) {
        let (width, height) = (video.video_width(), video.video_height());
        if let Some(open) = self.films.borrow_mut().get_mut(&id)
            && width > 0
            && !std::mem::replace(&mut open.is_seen, true)
        {
            let place = Place {
                name: String::new(),
                width,
                height,
                is_on_card: true,
            };
            self.news.tell(PlayerNews::Placed(id, Some(place)));
        }
    }

    fn tell_moment(&self, id: FilmId, video: &HtmlVideoElement) {
        let buffered = video.buffered();
        let part = |index| Some((buffered.start(index).ok()?, buffered.end(index).ok()?));
        let said = Said {
            is_paused: video.paused(),
            is_over: video.ended(),
            readiness: video.ready_state(),
            at: video.current_time(),
            loaded: (0..buffered.length()).filter_map(part).collect(),
        };
        self.news.tell(PlayerNews::Now(id, moment(&said)));
    }
}

/// Whether there is something to hear. Only some browsers tell, and in ways of their own.
fn has_sound(video: &HtmlVideoElement) -> bool {
    let of = |name: &str| Reflect::get(video, &name.into()).unwrap_or_default();
    if let Some(has_sound) = of("mozHasAudio").as_bool() {
        return has_sound;
    }
    let count = Reflect::get(&of("audioTracks"), &"length".into());
    count
        .ok()
        .and_then(|it| it.as_f64())
        .is_none_or(|it| it > 0.0)
}

#[expect(clippy::cast_precision_loss, reason = "no film is that long")]
fn seconds(ms: u64) -> f64 {
    ms as f64 / 1000.0
}

fn share(percent: u16) -> f64 {
    f64::from(percent) / 100.0
}

impl Films for Cinema {
    fn order(&self, order: PlayerOrder) {
        match order {
            PlayerOrder::Open(id, source) => {
                if self.open(id, source).is_err() {
                    self.news.tell(PlayerNews::Failed(id));
                }
            }
            PlayerOrder::Play(id) => self.play(id),
            PlayerOrder::Pause(id) => {
                self.want(id, false);
                if let Some(video) = self.video(id) {
                    let _ = video.pause();
                }
            }
            PlayerOrder::Seek(id, at_ms) => {
                if let Some(video) = self.video(id) {
                    video.set_current_time(seconds(at_ms));
                }
            }
            PlayerOrder::Volume(id, percent) => {
                if let Some(video) = self.video(id) {
                    video.set_volume(share(percent.min(100)));
                    // The volume of an iPhone is for its buttons only.
                    video.set_muted(percent == 0);
                }
            }
            PlayerOrder::Speed(id, percent) => {
                if let Some(video) = self.video(id) {
                    video.set_playback_rate(share(percent));
                }
            }
            // The browser knows how large it is.
            PlayerOrder::Draw(..) => {}
            PlayerOrder::Close(id) => {
                let open = self.films.borrow_mut().remove(&id);
                drop(open);
            }
        }
    }

    fn next(&self) -> Wait<PlayerNews> {
        let news = Rc::clone(&self.news);
        Box::pin(async move { news.next().await })
    }

    fn plays_hevc(&self) -> bool {
        // Safari does, and others where the graphics card can.
        let video = web_sys::window()
            .and_then(|it| it.document())
            .and_then(|it| it.create_element("video").ok())
            .and_then(|it| it.dyn_into::<HtmlVideoElement>().ok());
        video.is_some_and(|it| {
            ["hvc1", "hev1"].iter().any(|name| {
                !it.can_play_type(&format!("video/mp4; codecs=\"{name}\""))
                    .is_empty()
            })
        })
    }

    fn pictures(&self, film: FilmId) -> Element {
        let cinema = self.clone();
        rsx! {
            Screen { key: "{film:?}", cinema, film }
        }
    }
}

#[derive(Props, Clone, PartialEq)]
struct ScreenProps {
    cinema: Cinema,
    film: FilmId,
}

/// What the element of a film is put into.
#[expect(non_snake_case, reason = "a component")]
fn Screen(props: ScreenProps) -> Element {
    let ScreenProps { cinema, film } = props;
    rsx! {
        div {
            style: "width:100%;height:100%",
            onmounted: move |event| {
                if let Some(place) = event.downcast::<web_sys::Element>() {
                    cinema.hang(film, place);
                }
            },
        }
    }
}
