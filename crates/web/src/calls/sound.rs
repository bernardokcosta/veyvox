//! Everything that is heard of others: people, and shared screens.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use veyvox_call::engine::SpeakerSetup;
use veyvox_client::time::sleep;
use veyvox_protocol::media::Source;
use veyvox_voice::{Judge, LOOK_EVERY, decibels, gain, mean_square};
use wasm_bindgen::JsValue;
use web_sys::{
    AnalyserNode, GainNode, HtmlAudioElement, MediaStream, MediaStreamAudioSourceNode,
    MediaStreamTrack, js_sys::Array,
};

use super::{
    outlet::{Hold, Open, Outlet},
    speaking::Voices,
};
use crate::stats::Remote;

/// How many samples a level is measured over, 43 ms.
const WINDOW: u16 = 2048;

/// Hears one person, or what is shared by one.
struct Ear {
    remote: Remote,
    /// Chromium takes nothing from a track that no element plays. It is muted: what is heard
    /// is what goes through the context.
    element: HtmlAudioElement,
    source: MediaStreamAudioSourceNode,
    gain: GainNode,
    /// Only for voices.
    speech: Option<(AnalyserNode, Judge)>,
}

impl Drop for Ear {
    fn drop(&mut self) {
        let _ = self.source.disconnect();
        let _ = self.gain.disconnect();
        self.element.set_src_object(None);
    }
}

/// What several go through together.
struct Ways {
    open: Rc<Open>,
    all: GainNode,
    shares: GainNode,
}

impl Ways {
    fn new(open: Rc<Open>) -> Result<Self, JsValue> {
        let all = open.context.create_gain()?;
        all.connect_with_audio_node(&open.end)?;
        let shares = open.context.create_gain()?;
        shares.connect_with_audio_node(&all)?;
        Ok(Self { open, all, shares })
    }
}

/// What is heard of others, by the names of the tracks.
pub(super) struct Sound {
    outlet: Rc<Outlet>,
    voices: Rc<Voices>,
    ways: RefCell<Option<Rc<Ways>>>,
    ears: RefCell<HashMap<String, Ear>>,
    /// `None` outside of a call.
    call: RefCell<Option<(SpeakerSetup, Hold)>>,
}

impl Sound {
    pub(super) fn new(outlet: Rc<Outlet>, voices: Rc<Voices>) -> Self {
        Self {
            outlet,
            voices,
            ways: RefCell::default(),
            ears: RefCell::default(),
            call: RefCell::default(),
        }
    }

    /// Hears others in another way from now on.
    pub(super) fn set(&self, setup: Option<SpeakerSetup>) {
        self.outlet.set_in_call(setup.is_some());
        let Some(setup) = setup else {
            self.call.take();
            return;
        };
        self.outlet.set_device(setup.device.clone());
        let hold = self.call.take().map(|(_, hold)| hold);
        let hold = hold.unwrap_or_else(|| self.outlet.hold());
        *self.call.borrow_mut() = Some((setup, hold));
        self.adjust();
    }

    fn ways(&self) -> Result<Rc<Ways>, JsValue> {
        if let Some(ways) = &*self.ways.borrow() {
            return Ok(Rc::clone(ways));
        }
        let ways = Rc::new(Ways::new(self.outlet.open()?)?);
        *self.ways.borrow_mut() = Some(Rc::clone(&ways));
        Ok(ways)
    }

    /// Makes everything as loud as it should be.
    fn adjust(&self) {
        let (call, ways) = (self.call.borrow(), self.ways.borrow());
        let (Some((setup, _)), Some(ways)) = (&*call, &*ways) else {
            return;
        };
        ways.open.aim(&ways.all, gain(setup.volume));
        let attenuation = if self.voices.others_speak() {
            setup.attenuation.min(100)
        } else {
            0
        };
        ways.open
            .aim(&ways.shares, gain(100 - u16::from(attenuation)));
        for ear in self.ears.borrow().values() {
            ways.open.aim(&ear.gain, gain(volume_of(setup, ear.remote)));
        }
    }

    /// Hears one more.
    pub(super) fn hear(
        self: &Rc<Self>,
        remote: Remote,
        track: &MediaStreamTrack,
    ) -> Result<(), JsValue> {
        let ways = self.ways()?;
        let stream = MediaStream::new_with_tracks(&Array::of1(track))?;
        let element = HtmlAudioElement::new()?;
        element.set_muted(true);
        element.set_src_object(Some(&stream));
        if let Ok(plays) = element.play() {
            wasm_bindgen_futures::spawn_local(async move {
                // It begins with the next touch, if a browser wants one.
                let _ = crate::browser::done(plays).await;
            });
        }

        let context = &ways.open.context;
        let source = context.create_media_stream_source(&stream)?;
        let own = context.create_gain()?;
        // It may begin in the middle of a sound, which would click.
        own.gain().set_value(0.0);
        source.connect_with_audio_node(&own)?;
        let is_voice = remote.source == Source::Microphone;
        own.connect_with_audio_node(if is_voice { &ways.all } else { &ways.shares })?;
        let speech = if is_voice {
            let analyser = context.create_analyser()?;
            analyser.set_fft_size(WINDOW.into());
            source.connect_with_audio_node(&analyser)?;
            Some((analyser, Judge::new()))
        } else {
            None
        };

        let has_voices = self.has_voices();
        let ear = Ear {
            remote,
            element,
            source,
            gain: own,
            speech,
        };
        self.ears.borrow_mut().insert(track.id(), ear);
        self.adjust();
        if is_voice && !has_voices {
            wasm_bindgen_futures::spawn_local(Rc::clone(self).look());
        }
        Ok(())
    }

    pub(super) fn stop_hearing(&self, track: &str) {
        let ear = self.ears.borrow_mut().remove(track);
        drop(ear);
    }

    fn has_voices(&self) -> bool {
        self.ears.borrow().values().any(|ear| ear.speech.is_some())
    }

    /// Finds out who speaks, for as long as there are voices.
    async fn look(self: Rc<Self>) {
        let mut samples = vec![0.0; usize::from(WINDOW)];
        loop {
            let is_over = !self.has_voices();
            let mut speaking = Vec::new();
            for ear in self.ears.borrow_mut().values_mut() {
                if let Some((analyser, judge)) = &mut ear.speech {
                    analyser.get_float_time_domain_data(&mut samples);
                    if judge.look(decibels(mean_square(&samples))) {
                        speaking.push(ear.remote.user_id);
                    }
                }
            }
            if self.voices.set_others(speaking) {
                self.adjust();
            }
            if is_over {
                return;
            }
            sleep(LOOK_EVERY).await;
        }
    }
}

fn volume_of(setup: &SpeakerSetup, remote: Remote) -> u16 {
    let volumes = if remote.source == Source::Microphone {
        &setup.voices
    } else {
        &setup.shares
    };
    volumes.get(&remote.user_id).copied().unwrap_or(100)
}
