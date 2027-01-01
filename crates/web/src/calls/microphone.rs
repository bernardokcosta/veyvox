//! The own voice: from a microphone through what is done to it to what is sent.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use serde_json::{Value, json};
use veyvox_call::engine::{CaptureNews, EngineNews, MicrophoneSetup, Problem};
use veyvox_protocol::media::Source;
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{
    AudioWorkletNode, AudioWorkletNodeOptions, ChannelCountMode, MediaStreamAudioDestinationNode,
    MediaStreamAudioSourceNode, MessageEvent, MessagePort, Response,
    js_sys::{Array, Object, Reflect},
};

use super::{
    capture::{Captured, Feeds, first, open_device, problem_of, why_ended},
    devices,
    inbox::Inbox,
    links::object,
    news::News,
    outlet::{Hold, Open, Outlet},
    speaking::Voices,
};
use crate::browser::{asset, done};

/// The model of the filter for voices. It has the same name in every version of the page.
const MODEL: &str = "/models/deep-filter-net-3.bin";
/// What `voice.js` is called on the thread of the sound.
const PROGRAM: &str = "veyvox-voice";

/// A microphone that was opened.
struct Input {
    source: MediaStreamAudioSourceNode,
    _captured: Captured,
}

impl Drop for Input {
    fn drop(&mut self) {
        let _ = self.source.disconnect();
    }
}

/// What a voice goes through. It stays while the microphone is changed, so that what is sent
/// stays the same.
struct Desk {
    open: Rc<Open>,
    program: AudioWorkletNode,
    port: MessagePort,
    end: MediaStreamAudioDestinationNode,
    /// Whether the model is there, or on its way.
    has_model: Rc<Cell<bool>>,
    _hold: Hold,
}

impl Drop for Desk {
    fn drop(&mut self) {
        self.port.set_onmessage(None);
        self.port.close();
        let _ = self.program.disconnect();
        if let Some(track) = first(&self.end.stream().get_audio_tracks()) {
            track.stop();
        }
    }
}

/// What was opened, and for whom.
struct Opened {
    turn: u32,
    device: Option<String>,
    wishes: Value,
    /// The one the system used then.
    default: Option<String>,
    /// `None` if it could not be opened. Only another turn tries again.
    input: Option<Input>,
}

/// Opens the microphone, and closes it.
pub(super) struct Microphone {
    inbox: Rc<Inbox<Option<MicrophoneSetup>>>,
    outlet: Rc<Outlet>,
    voices: Rc<Voices>,
    feeds: Rc<Feeds>,
    news: Rc<News>,
    is_measured: Rc<Cell<bool>>,
    desk: RefCell<Option<Desk>>,
    opened: RefCell<Option<Opened>>,
    /// It ended by itself.
    has_ended: Rc<Cell<bool>>,
}

impl Microphone {
    pub(super) fn begin(
        outlet: Rc<Outlet>,
        voices: Rc<Voices>,
        feeds: Rc<Feeds>,
        news: Rc<News>,
    ) -> Rc<Self> {
        let microphone = Rc::new(Self {
            inbox: Rc::new(Inbox::new()),
            outlet,
            voices,
            feeds,
            news,
            is_measured: Rc::default(),
            desk: RefCell::default(),
            opened: RefCell::default(),
            has_ended: Rc::default(),
        });
        let worker = Rc::clone(&microphone);
        wasm_bindgen_futures::spawn_local(async move {
            loop {
                let wanted = worker.inbox.next().await;
                worker.follow(wanted).await;
            }
        });
        microphone
    }

    pub(super) fn want(&self, setup: Option<MicrophoneSetup>) {
        self.inbox.put(setup);
    }

    /// Whether its level is told.
    pub(super) fn measure(&self, is_wanted: bool) {
        self.is_measured.set(is_wanted);
        self.inbox.again();
    }

    /// Something was plugged in or out: the system may use another one now.
    pub(super) async fn devices_changed(&self) {
        let default = devices::list()
            .await
            .ok()
            .and_then(|it| it.default_microphone);
        let mut opened = self.opened.borrow_mut();
        if let Some(opened) = opened.as_mut().filter(|it| it.device.is_none())
            && default.is_some()
            && opened.default != default
            && opened.input.is_some()
        {
            // It is opened again because it is not what was wished any more.
            opened.wishes = Value::Null;
            opened.default = default;
            self.inbox.again();
        }
    }

    async fn follow(&self, wanted: Option<MicrophoneSetup>) {
        let Some(setup) = wanted else {
            self.close();
            return;
        };
        if self.has_ended.replace(false) && self.is_lost(&setup).await {
            return;
        }

        let wishes = wishes_of(&setup);
        let is_same = |opened: &Opened| opened.turn == setup.turn && opened.device == setup.device;
        let present = self
            .opened
            .borrow()
            .as_ref()
            .filter(|it| is_same(it))
            .map(|opened| {
                let is_open = opened.input.is_some();
                (is_open, is_open && opened.wishes != wishes)
            });
        match present {
            // Only another turn tries again.
            Some((false, _)) => {}
            Some((true, false)) => self.tell_program(&setup),
            Some((true, true)) => {
                match self.input(&setup, &wishes).await {
                    Ok(input) => self.replace(&setup, wishes, input).await,
                    // The one before goes on.
                    Err(error) => {
                        tracing::warn!(?error, "the microphone stays as it is");
                        if let Some(opened) = &mut *self.opened.borrow_mut() {
                            opened.wishes = wishes;
                        }
                    }
                }
                self.tell_program(&setup);
            }
            None => self.open(&setup, wishes).await,
        }
    }

    async fn open(&self, setup: &MicrophoneSetup, wishes: Value) {
        let turn = setup.turn;
        match self.input(setup, &wishes).await {
            Ok(input) => {
                self.replace(setup, wishes, input).await;
                self.tell_program(setup);
                self.news.capture(CaptureNews::MicrophoneOpened { turn });
                // Now the browser says what they are called.
                devices::tell(Rc::clone(&self.news));
            }
            Err(error) => {
                tracing::warn!(?error, "the microphone cannot be opened");
                self.fail(setup, problem_of(&error));
            }
        }
    }

    fn fail(&self, setup: &MicrophoneSetup, problem: Problem) {
        self.close();
        *self.opened.borrow_mut() = Some(Opened {
            turn: setup.turn,
            device: setup.device.clone(),
            wishes: Value::Null,
            default: None,
            input: None,
        });
        self.news.capture(CaptureNews::MicrophoneFailed {
            turn: setup.turn,
            problem,
        });
    }

    /// Whether an open microphone that ended is gone for good.
    async fn is_lost(&self, setup: &MicrophoneSetup) -> bool {
        let is_present = {
            let opened = self.opened.borrow();
            let opened = opened.as_ref().filter(|it| it.input.is_some());
            opened.is_some_and(|it| it.turn == setup.turn && it.device == setup.device)
        };
        if !is_present {
            return false;
        }
        let problem = why_ended("microphone").await;
        if problem == Problem::Missing && setup.device.is_none() {
            // The system has another one, or none, which opening it shows.
            let wishes = wishes_of(setup);
            if let Ok(input) = self.input(setup, &wishes).await {
                self.replace(setup, wishes, input).await;
                self.tell_program(setup);
                return true;
            }
        }
        self.fail(setup, problem);
        true
    }

    /// Opens a microphone and leads it into the program.
    async fn input(&self, setup: &MicrophoneSetup, wishes: &Value) -> Result<Input, JsValue> {
        let stream = open_device(&json!({ "audio": wishes })).await?;
        let track = first(&stream.get_audio_tracks()).ok_or("a capture without a sound")?;
        let (has_ended, inbox) = (Rc::clone(&self.has_ended), Rc::clone(&self.inbox));
        let captured = Captured::new(track, move || {
            has_ended.set(true);
            inbox.again();
        });

        if self.desk.borrow().is_none() {
            let desk = self.desk(setup).await?;
            *self.desk.borrow_mut() = Some(desk);
        }
        let desk = self.desk.borrow();
        let desk = desk.as_ref().ok_or("nothing to go through")?;
        let source = desk.open.context.create_media_stream_source(&stream)?;
        source.connect_with_audio_node(&desk.program)?;
        Ok(Input {
            source,
            _captured: captured,
        })
    }

    async fn replace(&self, setup: &MicrophoneSetup, wishes: Value, input: Input) {
        let default = devices::list()
            .await
            .ok()
            .and_then(|it| it.default_microphone);
        let before = self.opened.borrow_mut().replace(Opened {
            turn: setup.turn,
            device: setup.device.clone(),
            wishes,
            default,
            input: Some(input),
        });
        drop(before);
    }

    async fn desk(&self, setup: &MicrophoneSetup) -> Result<Desk, JsValue> {
        let hold = self.outlet.hold();
        let open = self.outlet.open()?;
        let program = program();
        open.load_voice().await?;
        let program = program.await?;

        let about = Object::new();
        Reflect::set(&about, &"program".into(), &program)?;
        Reflect::set(&about, &"setup".into(), &self.settings(setup))?;
        let options = AudioWorkletNodeOptions::new();
        // A voice comes from one place, whatever the microphone says.
        options.set_channel_count(1);
        options.set_channel_count_mode(ChannelCountMode::Explicit);
        options.set_output_channel_count(&Array::of1(&1.into()));
        options.set_processor_options(Some(&about));
        let program = AudioWorkletNode::new_with_options(&open.context, PROGRAM, &options)?;
        let port = program.port()?;
        let end = open.context.create_media_stream_destination()?;
        end.set_channel_count(1);
        program.connect_with_audio_node(&end)?;

        self.hear(&port);
        let track = first(&end.stream().get_audio_tracks()).ok_or("nothing to send")?;
        self.feeds.set(Source::Microphone, Some(track));
        Ok(Desk {
            open,
            program,
            port,
            end,
            has_model: Rc::default(),
            _hold: hold,
        })
    }

    fn hear(&self, port: &MessagePort) {
        let (voices, news) = (Rc::clone(&self.voices), Rc::clone(&self.news));
        let is_measured = Rc::clone(&self.is_measured);
        let heard = wasm_bindgen::closure::Closure::<dyn FnMut(MessageEvent)>::new(
            move |event: MessageEvent| {
                let said = event.data();
                let word = |name: &str| Reflect::get(&said, &name.into()).unwrap_or_default();
                voices.set_own(word("isVoice").is_truthy());
                if let Some(level) = word("level").as_f64().filter(|_| is_measured.get()) {
                    #[expect(clippy::cast_possible_truncation, reason = "it was one")]
                    let decibels = level as f32;
                    news.mention(EngineNews::Level {
                        decibels,
                        is_voice: word("isVoiceLevel").is_truthy(),
                    });
                }
            },
        );
        port.set_onmessage(Some(heard.as_ref().unchecked_ref()));
        // The port keeps it as long as it is open.
        heard.into_js_value();
    }

    fn settings(&self, setup: &MicrophoneSetup) -> JsValue {
        object(&json!({
            "isolates": setup.isolates_voice,
            "volume": setup.volume,
            "gate": setup.gate,
            "isSilenced": setup.is_silenced,
            "isMeasured": self.is_measured.get(),
        }))
    }

    fn tell_program(&self, setup: &MicrophoneSetup) {
        if let Some(desk) = &*self.desk.borrow() {
            let _ = desk.port.post_message(&self.settings(setup));
            if setup.isolates_voice && !desk.has_model.replace(true) {
                teach(desk.port.clone(), Rc::clone(&desk.has_model));
            }
        }
    }

    fn close(&self) {
        let opened = self.opened.borrow_mut().take();
        drop(opened);
        let desk = self.desk.borrow_mut().take();
        if desk.is_some() {
            self.feeds.set(Source::Microphone, None);
        }
        drop(desk);
        self.has_ended.set(false);
        self.voices.set_own(false);
    }
}

fn wishes_of(setup: &MicrophoneSetup) -> Value {
    let mut wishes = json!({
        "echoCancellation": setup.cancels_echo,
        "noiseSuppression": setup.suppresses_noise,
        "autoGainControl": setup.levels,
        "channelCount": { "ideal": 1 },
    });
    if let Some(device) = &setup.device {
        wishes["deviceId"] = json!({ "exact": device });
    }
    wishes
}

/// Gives the model to the program once it is loaded. Until then, and if it cannot be loaded,
/// that has a simpler filter.
fn teach(port: MessagePort, has_model: Rc<Cell<bool>>) {
    wasm_bindgen_futures::spawn_local(async move {
        let taught = match loaded(MODEL).await {
            Ok(model) => port.post_message_with_transferable(&model, &Array::of1(&model)),
            Err(error) => Err(error),
        };
        if let Err(error) = taught {
            tracing::warn!(?error, "voices are isolated in the simple way");
            has_model.set(false);
        }
    });
}

/// What `voice.js` runs.
async fn program() -> Result<JsValue, JsValue> {
    let window = web_sys::window().ok_or(JsValue::NULL)?;
    loaded(&asset(&window, "voice.wasm")).await
}

/// What is in a file of the page. The browser keeps it.
async fn loaded(address: &str) -> Result<JsValue, JsValue> {
    let window = web_sys::window().ok_or(JsValue::NULL)?;
    let answer: Response = done(window.fetch_with_str(address)).await?.dyn_into()?;
    if !answer.ok() {
        return Err(answer.status().into());
    }
    done(answer.array_buffer()?).await
}
