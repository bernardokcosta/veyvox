//! Pictures of a call, in as many places of the page as they are shown in.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

use veyvox_call::engine::{EngineNews, Place, View};
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{Event, HtmlVideoElement, MediaStream, MediaStreamTrack, js_sys::Array};

use super::news::News;
use crate::browser::{Listener, done};

/// The events after which pictures may have another size.
const SIZES: [&str; 2] = ["loadedmetadata", "resize"];

/// Something that shows pictures. It says how large they are.
struct Screen {
    video: HtmlVideoElement,
    _sizes: Vec<Listener<Event>>,
}

impl Drop for Screen {
    fn drop(&mut self) {
        self.video.set_src_object(None);
    }
}

type OnSize = Rc<dyn Fn(u32, u32)>;

/// What is captured or received at the moment.
struct Pictures {
    track: String,
    stream: MediaStream,
    on_size: Option<OnSize>,
}

#[derive(Default)]
struct Frame {
    pictures: Option<Pictures>,
    screens: HashMap<u32, Screen>,
    /// Tells the size while they are shown nowhere.
    spare: Option<Screen>,
    size: Option<(u32, u32)>,
}

/// Where the pictures of a call are shown.
pub(super) struct Gallery {
    frames: Rc<RefCell<HashMap<View, Frame>>>,
    news: Rc<News>,
    places: Cell<u32>,
}

impl Gallery {
    pub(super) fn new(news: Rc<News>) -> Self {
        Self {
            frames: Rc::default(),
            news,
            places: Cell::new(0),
        }
    }

    pub(super) fn new_place(&self) -> u32 {
        let place = self.places.get();
        self.places.set(place.wrapping_add(1));
        place
    }

    /// Shows a view in an element of the page, now and when there are pictures.
    pub(super) fn hang(&self, view: View, place: u32, video: HtmlVideoElement) {
        let Ok(screen) = self.screen(view, video) else {
            return;
        };
        let mut frames = self.frames.borrow_mut();
        let frame = frames.entry(view).or_default();
        if let Some(pictures) = &frame.pictures {
            show(&screen.video, &pictures.stream);
        }
        let before = frame.screens.insert(place, screen);
        let spare = frame.spare.take();
        drop(frames);
        drop((before, spare));
    }

    pub(super) fn unhang(&self, view: View, place: u32) {
        let mut frames = self.frames.borrow_mut();
        let Some(frame) = frames.get_mut(&view) else {
            return;
        };
        let screen = frame.screens.remove(&place);
        let is_unused = frame.screens.is_empty();
        if is_unused && frame.pictures.is_none() {
            frames.remove(&view);
        }
        drop(frames);
        drop(screen);
        if is_unused {
            self.keep_spare(view);
        }
    }

    /// There are pictures from now on. `on_size` hears how large they are, whenever that
    /// changes.
    pub(super) fn put_up(
        &self,
        view: View,
        track: &MediaStreamTrack,
        on_size: Option<OnSize>,
    ) -> Result<(), JsValue> {
        let stream = MediaStream::new_with_tracks(&Array::of1(track))?;
        let mut frames = self.frames.borrow_mut();
        let frame = frames.entry(view).or_default();
        for screen in frame.screens.values().chain(&frame.spare) {
            show(&screen.video, &stream);
        }
        frame.size = None;
        frame.pictures = Some(Pictures {
            track: track.id(),
            stream,
            on_size,
        });
        drop(frames);
        self.keep_spare(view);
        Ok(())
    }

    /// There are none any more, unless others took their place.
    pub(super) fn take_down(&self, view: View, track: &str) {
        let mut frames = self.frames.borrow_mut();
        let Some(frame) = frames.get_mut(&view) else {
            return;
        };
        if frame.pictures.as_ref().is_none_or(|it| it.track != track) {
            return;
        }
        for screen in frame.screens.values() {
            screen.video.set_src_object(None);
        }
        let gone = (frame.pictures.take(), frame.spare.take());
        frame.size = None;
        if frame.screens.is_empty() {
            frames.remove(&view);
        }
        drop(frames);
        drop(gone);
        self.news.tell(EngineNews::Placed(view, None));
    }

    /// Lets something that nobody sees tell the size while they are not shown.
    fn keep_spare(&self, view: View) {
        let is_wanted = self.frames.borrow().get(&view).is_some_and(|frame| {
            frame.pictures.is_some() && frame.screens.is_empty() && frame.spare.is_none()
        });
        if !is_wanted {
            return;
        }
        let document = web_sys::window().and_then(|window| window.document());
        let video = document.and_then(|document| document.create_element("video").ok());
        let video = video.and_then(|video| video.dyn_into().ok());
        let Some(Ok(screen)) = video.map(|video| self.screen(view, video)) else {
            return;
        };
        if let Some(frame) = self.frames.borrow_mut().get_mut(&view)
            && let Some(pictures) = &frame.pictures
        {
            show(&screen.video, &pictures.stream);
            frame.spare = Some(screen);
        }
    }

    fn screen(&self, view: View, video: HtmlVideoElement) -> Result<Screen, JsValue> {
        // As properties: the attributes only count when the page is read.
        video.set_muted(true);
        video.set_attribute("playsinline", "true")?;
        let mut listeners = Vec::new();
        for event in SIZES {
            let frames = Rc::downgrade(&self.frames);
            let (of_event, news) = (video.clone(), Rc::clone(&self.news));
            listeners.push(Listener::new(&video, event, move |_: Event| {
                let size = (of_event.video_width(), of_event.video_height());
                if let Some(frames) = frames.upgrade()
                    && size.0 > 0
                    && size.1 > 0
                {
                    sized(&frames, &news, view, size);
                }
            })?);
        }
        Ok(Screen {
            video,
            _sizes: listeners,
        })
    }
}

fn sized(frames: &RefCell<HashMap<View, Frame>>, news: &News, view: View, size: (u32, u32)) {
    let mut frames = frames.borrow_mut();
    let Some(frame) = frames.get_mut(&view) else {
        return;
    };
    // An element may still say something about what was there before.
    let Some(pictures) = &frame.pictures else {
        return;
    };
    let on_size = pictures.on_size.clone();
    if frame.size.replace(size) == Some(size) {
        return;
    }
    drop(frames);

    let (width, height) = size;
    news.tell(EngineNews::Placed(
        view,
        Some(Place {
            name: String::new(),
            width,
            height,
            is_on_card: true,
        }),
    ));
    if let Some(on_size) = on_size {
        on_size(width, height);
    }
}

fn show(video: &HtmlVideoElement, stream: &MediaStream) {
    video.set_src_object(Some(stream));
    if let Ok(plays) = video.play() {
        wasm_bindgen_futures::spawn_local(async move {
            // It says no when others take their place at once.
            let _ = done(plays).await;
        });
    }
}
