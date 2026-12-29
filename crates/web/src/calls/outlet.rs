//! Everything that is heard goes through one audio context, which is asleep while there is
//! nothing to hear.
//!
//! A browser lets a page make sounds only after somebody touched it, and may stop it at any
//! time. While somebody needs it, it is woken up again.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use tokio::sync::OnceCell;
use veyvox_client::time::{sleep, timeout};
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{
    AudioContext, AudioContextOptions, Event, GainNode, OscillatorNode,
    js_sys::{Function, Promise, Reflect},
};

use crate::browser::{Listener, asset, done};

/// Samples per second. Everything is mixed at this rate.
#[expect(clippy::cast_precision_loss, reason = "the rate is exact as this too")]
pub(super) const RATE: f32 = veyvox_voice::RATE as f32;

/// How much is kept ready, in seconds. By default it is one piece of 10 ms: when a game or an
/// encoder holds the processor for longer than that, every voice crackles at once.
const READY: f64 = 0.03;
/// How long it stays awake for the next sound.
const LINGER: Duration = Duration::from_millis(1500);
/// A browser that waits for somebody to touch the page does not say so.
const WAKES_WITHIN: Duration = Duration::from_secs(1);
/// When it is tried again after the system stopped it within a call. A game in full screen
/// gets every touch, so nobody would wake it up.
const TRY_AGAIN_AFTER: [Duration; 5] = [
    Duration::from_millis(250),
    Duration::from_secs(1),
    Duration::from_secs(3),
    Duration::from_secs(10),
    Duration::from_secs(30),
];
/// How long a change of a volume takes, in seconds, as in the app.
const RAMP: f64 = 0.015;
/// How much louder everything is played, 3 dB, as in the app.
const BOOST: f32 = 1.41;
/// What counts as being touched.
const TOUCHES: [&str; 4] = ["pointerdown", "pointerup", "keydown", "touchend"];

/// The context, and what everything goes through at its end.
pub(super) struct Open {
    pub(super) context: AudioContext,
    /// Where something is heard as loud as it is.
    pub(super) end: GainNode,
    voice: OnceCell<()>,
}

impl Open {
    fn new() -> Result<Self, JsValue> {
        let options = AudioContextOptions::new();
        options.set_sample_rate(RATE);
        options.set_latency_hint_f64(READY);
        let context = AudioContext::new_with_context_options(&options)?;

        // Only what would be too loud is changed, quickly and for a moment.
        let limiter = context.create_dynamics_compressor()?;
        limiter.threshold().set_value(-1.0);
        limiter.knee().set_value(0.5);
        limiter.ratio().set_value(4.0);
        limiter.attack().set_value(0.0005);
        limiter.release().set_value(0.01);
        let end = context.create_gain()?;
        end.gain().set_value(BOOST);
        end.connect_with_audio_node(&limiter)?;
        limiter.connect_with_audio_node(&context.destination())?;
        Ok(Self {
            context,
            end,
            voice: OnceCell::new(),
        })
    }

    /// `web-sys` does not know `interrupted`, which is what Safari says during a phone call.
    fn state(&self) -> String {
        let state = Reflect::get(&self.context, &"state".into()).ok();
        state
            .and_then(|state| state.as_string())
            .unwrap_or_default()
    }

    pub(super) fn is_running(&self) -> bool {
        self.state() == "running"
    }

    /// Goes to another volume without a click.
    pub(super) fn aim(&self, node: &GainNode, gain: f32) {
        let (now, volume) = (self.context.current_time(), node.gain());
        let is_done = volume
            .cancel_scheduled_values(now)
            .and_then(|_| volume.set_value_at_time(volume.value(), now))
            .and_then(|_| volume.linear_ramp_to_value_at_time(gain, now + RAMP));
        if is_done.is_err() {
            volume.set_value(gain);
        }
    }

    /// When a volume that is aimed at now is reached.
    pub(super) fn soon(&self) -> f64 {
        self.context.current_time() + RAMP
    }

    /// Brings the program for the voice to the thread of the sound, once.
    pub(super) async fn load_voice(&self) -> Result<(), JsValue> {
        let load = || async {
            let window = web_sys::window().ok_or(JsValue::NULL)?;
            let address = asset(&window, "voice.js");
            done(self.context.audio_worklet()?.add_module(&address)?).await?;
            Ok::<_, JsValue>(())
        };
        self.voice.get_or_try_init(load).await.copied()
    }
}

/// Keeps a graph alive that is silent for long: Safari stops one otherwise.
struct Hum(OscillatorNode);

impl Hum {
    fn new(context: &AudioContext) -> Result<Self, JsValue> {
        let hum = context.create_oscillator()?;
        hum.frequency().set_value(20.0);
        let gain = context.create_gain()?;
        gain.gain().set_value(0.000_01);
        hum.connect_with_audio_node(&gain)?;
        gain.connect_with_audio_node(&context.destination())?;
        hum.start()?;
        Ok(Self(hum))
    }
}

impl Drop for Hum {
    fn drop(&mut self) {
        let _ = self.0.stop();
        let _ = self.0.disconnect();
    }
}

/// The way to the speakers.
#[derive(Default)]
pub(super) struct Outlet {
    open: RefCell<Option<Rc<Open>>>,
    holds: Cell<u32>,
    hum: RefCell<Option<Hum>>,
    device: RefCell<Option<String>>,
    was_interrupted: Cell<bool>,
    is_trying: Cell<bool>,
}

/// Keeps it awake.
pub(super) struct Hold(Rc<Outlet>);

impl Drop for Hold {
    fn drop(&mut self) {
        let outlet = Rc::clone(&self.0);
        outlet.holds.set(outlet.holds.get().saturating_sub(1));
        if outlet.holds.get() == 0 {
            wasm_bindgen_futures::spawn_local(async move {
                sleep(LINGER).await;
                outlet.sleep_if_unused();
            });
        }
    }
}

impl Outlet {
    /// The context, which is made when it is needed for the first time.
    pub(super) fn open(self: &Rc<Self>) -> Result<Rc<Open>, JsValue> {
        if let Some(open) = &*self.open.borrow() {
            return Ok(Rc::clone(open));
        }
        let open = Rc::new(Open::new()?);
        *self.open.borrow_mut() = Some(Rc::clone(&open));
        self.listen(&open)?;
        self.choose(&open);
        Ok(open)
    }

    fn listen(self: &Rc<Self>, open: &Open) -> Result<(), JsValue> {
        let outlet = Rc::downgrade(self);
        Listener::new(&open.context, "statechange", move |_: Event| {
            if let Some(outlet) = outlet.upgrade() {
                outlet.state_changed();
            }
        })?
        .forever();

        let window = web_sys::window().ok_or(JsValue::NULL)?;
        for touch in TOUCHES {
            let outlet = Rc::downgrade(self);
            Listener::new(&window, touch, move |_: Event| {
                // What nobody hears stays asleep.
                if let Some(outlet) = outlet.upgrade().filter(|outlet| outlet.holds.get() > 0) {
                    outlet.wake();
                }
            })?
            .forever();
        }
        Ok(())
    }

    pub(super) fn hold(self: &Rc<Self>) -> Hold {
        self.holds.set(self.holds.get() + 1);
        self.wake();
        Hold(Rc::clone(self))
    }

    /// Within a call it stays alive also while nobody says anything.
    pub(super) fn set_in_call(self: &Rc<Self>, is_in_call: bool) {
        if !is_in_call {
            self.hum.take();
            self.was_interrupted.set(false);
        } else if self.hum.borrow().is_none()
            && let Ok(open) = self.open()
        {
            *self.hum.borrow_mut() = Hum::new(&open.context).ok();
        }
    }

    /// Plays on other speakers. `None` for those of the system.
    pub(super) fn set_device(&self, device: Option<String>) {
        if *self.device.borrow() == device {
            return;
        }
        *self.device.borrow_mut() = device;
        self.choose_again();
    }

    /// The speakers may be there again, or not any more.
    pub(super) fn choose_again(&self) {
        if let Some(open) = &*self.open.borrow() {
            self.choose(open);
        }
    }

    fn choose(&self, open: &Open) {
        let device = self.device.borrow().clone().unwrap_or_default();
        // Not every browser can: there it is up to the system.
        let choose = Reflect::get(&open.context, &"setSinkId".into()).ok();
        let Some(choose) = choose.and_then(|it| it.dyn_into::<Function>().ok()) else {
            return;
        };
        let chosen = choose.call1(&open.context, &device.into());
        if let Some(chosen) = chosen.ok().and_then(|it| it.dyn_into::<Promise>().ok()) {
            wasm_bindgen_futures::spawn_local(async move {
                if let Err(error) = done(chosen).await {
                    tracing::warn!(?error, "the chosen speakers cannot be used");
                }
            });
        }
    }

    fn wake(self: &Rc<Self>) {
        let is_awake = self
            .open
            .borrow()
            .as_ref()
            .is_some_and(|it| it.is_running());
        if is_awake && !self.was_interrupted.get() {
            return;
        }
        let outlet = Rc::clone(self);
        wasm_bindgen_futures::spawn_local(async move {
            outlet.awake().await;
        });
    }

    /// Whether something can be heard now. It is tried for a moment.
    pub(super) async fn awake(self: &Rc<Self>) -> bool {
        let open = match self.open() {
            Ok(open) => open,
            Err(error) => {
                tracing::error!(?error, "nothing can be heard");
                return false;
            }
        };
        let wake = async {
            if open.is_running() {
                if !self.was_interrupted.get() {
                    return Ok(());
                }
                // Safari says that it runs after a phone call, and is silent.
                done(open.context.suspend()?).await?;
            }
            done(open.context.resume()?).await.map(|_| ())
        };
        if let Ok(Err(error)) = timeout(WAKES_WITHIN, wake).await {
            tracing::warn!(?error, "the sound does not begin");
        }
        let is_running = open.is_running();
        if is_running {
            self.was_interrupted.set(false);
        }
        is_running
    }

    fn sleep_if_unused(&self) {
        if self.holds.get() == 0
            && let Some(open) = &*self.open.borrow()
            && open.is_running()
            && let Ok(asleep) = open.context.suspend()
        {
            wasm_bindgen_futures::spawn_local(async move {
                let _ = done(asleep).await;
            });
        }
    }

    fn state_changed(self: &Rc<Self>) {
        let state = self.open.borrow().as_ref().map(|open| open.state());
        let is_in_call = self.hum.borrow().is_some();
        match state.as_deref() {
            Some("interrupted") if is_in_call => self.was_interrupted.set(true),
            Some("suspended") if is_in_call && !self.is_trying.replace(true) => {
                let outlet = Rc::clone(self);
                wasm_bindgen_futures::spawn_local(async move {
                    for wait in TRY_AGAIN_AFTER {
                        sleep(wait).await;
                        if outlet.hum.borrow().is_none() || outlet.awake().await {
                            break;
                        }
                    }
                    outlet.is_trying.set(false);
                });
            }
            _ => {}
        }
    }
}
