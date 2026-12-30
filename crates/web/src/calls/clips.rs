//! Sounds of the app, also outside of a call.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

use tokio::sync::Notify;
use veyvox_call::engine::{Clip, Cue, EngineNews, Playing};
use veyvox_voice::gain;
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{AudioBuffer, AudioBufferSourceNode, AudioContext, Event, GainNode, Response};

use super::{news::News, outlet::Outlet};
use crate::browser::{Listener, done};

/// The tone, as in the app.
const TONE_HZ: f32 = 440.0;
const TONE_LEVEL: f32 = 0.15;
/// How long it lasts and how long it gets louder, in samples.
const TONE_LENGTH: u16 = 19_200;
const TONE_RISE: u16 = 960;

struct Sounding {
    id: u32,
    gain: GainNode,
    /// `None` until its file was read.
    source: RefCell<Option<AudioBufferSourceNode>>,
    is_over: Cell<bool>,
    ended: Notify,
}

impl Sounding {
    fn end(&self) {
        self.is_over.set(true);
        self.ended.notify_one();
    }
}

/// Everything of the app that is heard at the moment.
pub(super) struct Clips {
    outlet: Rc<Outlet>,
    news: Rc<News>,
    sounding: RefCell<HashMap<u32, Rc<Sounding>>>,
    /// They are heard again and again.
    cues: RefCell<HashMap<Cue, AudioBuffer>>,
}

impl Clips {
    pub(super) fn new(outlet: Rc<Outlet>, news: Rc<News>) -> Self {
        Self {
            outlet,
            news,
            sounding: RefCell::default(),
            cues: RefCell::default(),
        }
    }

    pub(super) fn play(self: &Rc<Self>, playing: Playing) {
        let id = playing.id;
        let clips = Rc::clone(self);
        wasm_bindgen_futures::spawn_local(async move {
            let was_heard = clips.sound(playing).await.unwrap_or_else(|error| {
                tracing::warn!(?error, "a sound cannot be played");
                Some(false)
            });
            if let Some(was_heard) = was_heard {
                clips.news.tell(EngineNews::Played { id, was_heard });
            }
        });
    }

    /// Whether it was heard, when it is over. `None` if another one took its place.
    async fn sound(&self, playing: Playing) -> Result<Option<bool>, JsValue> {
        let _hold = self.outlet.hold();
        let open = self.outlet.open()?;
        let own = open.context.create_gain()?;
        own.gain().set_value(gain(playing.volume));
        // It is as loud as it says, also for somebody who hears nobody else.
        own.connect_with_audio_node(&open.end)?;
        let sounding = Rc::new(Sounding {
            id: playing.id,
            gain: own,
            source: RefCell::default(),
            is_over: Cell::new(false),
            ended: Notify::new(),
        });
        let before = self
            .sounding
            .borrow_mut()
            .insert(playing.id, Rc::clone(&sounding));
        if let Some(before) = before {
            before.end();
        }

        let was_heard = self.sound_out(&playing, &sounding, &open.context).await;
        if let Some(source) = sounding.source.take() {
            let _ = source.disconnect();
        }
        let _ = sounding.gain.disconnect();
        let mut all = self.sounding.borrow_mut();
        let is_present = all
            .get(&sounding.id)
            .is_some_and(|present| Rc::ptr_eq(present, &sounding));
        if !is_present {
            return Ok(None);
        }
        all.remove(&sounding.id);
        was_heard.map(Some)
    }

    async fn sound_out(
        &self,
        playing: &Playing,
        sounding: &Rc<Sounding>,
        context: &AudioContext,
    ) -> Result<bool, JsValue> {
        // Nobody wants to hear a message that came an hour ago, but whoever is called hears it
        // as soon as the page may make a sound.
        if !self.outlet.awake().await && !playing.repeats {
            return Ok(false);
        }
        let buffer = self.read(&playing.clip, context).await?;
        if sounding.is_over.get() {
            return Ok(false);
        }

        let source = context.create_buffer_source()?;
        source.set_buffer(Some(&buffer));
        source.set_loop(playing.repeats);
        source.connect_with_audio_node(&sounding.gain)?;
        let of_listener = Rc::clone(sounding);
        let _ended = Listener::new(&source, "ended", move |_: Event| of_listener.end())?;
        source.start()?;
        *sounding.source.borrow_mut() = Some(source);
        while !sounding.is_over.get() {
            sounding.ended.notified().await;
        }
        Ok(true)
    }

    async fn read(&self, clip: &Clip, context: &AudioContext) -> Result<AudioBuffer, JsValue> {
        match clip {
            Clip::Tone => tone(context),
            Clip::File(address) => fetched(address, context).await,
            Clip::Cue(cue) => {
                if let Some(kept) = self.cues.borrow().get(cue) {
                    return Ok(kept.clone());
                }
                let name = serde_json::to_value(cue).map_err(|error| error.to_string())?;
                let name = name.as_str().unwrap_or_default();
                let read = fetched(&format!("/sounds/{name}.ogg"), context).await?;
                self.cues.borrow_mut().insert(*cue, read.clone());
                Ok(read)
            }
        }
    }

    pub(super) fn play_at(&self, id: u32, volume: u16) {
        if let Some(sounding) = self.sounding.borrow().get(&id)
            && let Ok(open) = self.outlet.open()
        {
            open.aim(&sounding.gain, gain(volume));
        }
    }

    pub(super) fn hush(&self, id: u32) {
        let Some(sounding) = self.sounding.borrow().get(&id).cloned() else {
            return;
        };
        let source = sounding.source.borrow();
        if let Some(source) = &*source
            && let Ok(open) = self.outlet.open()
        {
            open.aim(&sounding.gain, 0.0);
            // Without a running clock it would not end.
            let is_stopping = open.is_running()
                && web_sys::AudioScheduledSourceNode::stop_with_when(source, open.soon()).is_ok();
            if is_stopping {
                return;
            }
        }
        sounding.end();
    }
}

async fn fetched(address: &str, context: &AudioContext) -> Result<AudioBuffer, JsValue> {
    let window = web_sys::window().ok_or(JsValue::NULL)?;
    let answer: Response = done(window.fetch_with_str(address)).await?.dyn_into()?;
    if !answer.ok() {
        return Err(answer.status().into());
    }
    let file = done(answer.array_buffer()?).await?.dyn_into()?;
    done(context.decode_audio_data(&file)?).await?.dyn_into()
}

fn tone(context: &AudioContext) -> Result<AudioBuffer, JsValue> {
    let samples: Vec<f32> = (0..TONE_LENGTH)
        .map(|at| {
            let rises = f32::from(at.min(TONE_LENGTH - at)) / f32::from(TONE_RISE);
            let phase = f32::from(at) * TONE_HZ * std::f32::consts::TAU / super::outlet::RATE;
            phase.sin() * TONE_LEVEL * rises.min(1.0)
        })
        .collect();
    let buffer = context.create_buffer(1, TONE_LENGTH.into(), super::outlet::RATE)?;
    buffer.copy_to_channel(&samples, 0)?;
    Ok(buffer)
}
