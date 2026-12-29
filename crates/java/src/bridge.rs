//! The way to Java and back.

use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicU64, Ordering},
};

use jni::{
    Env, JValue, JavaVM, jni_sig, jni_str,
    objects::{JClass, JObject, JString},
    refs::Global,
};
use ndk::native_window::NativeWindow;
use parking_lot::Mutex;
use serde::de::DeserializeOwned;

use crate::{Question, Told};

/// Why Java gave no answer.
#[derive(Debug, thiserror::Error)]
enum Trouble {
    #[error("nothing began yet")]
    TooEarly,
    #[error("Java failed: {0}")]
    Java(#[from] jni::errors::Error),
    #[error("it is not what was asked for: {0}")]
    Words(#[from] serde_json::Error),
}

/// The class that answers. It is found once: later threads know no classes of the app.
static SHELL: OnceLock<Global<JClass<'static>>> = OnceLock::new();
static LISTENERS: Mutex<Vec<(u64, Listener)>> = Mutex::new(Vec::new());
static LAST: AtomicU64 = AtomicU64::new(0);

type Listener = Arc<dyn Fn(&Told) + Send + Sync>;

/// Has to come first, from a method that Java calls.
///
/// # Errors
///
/// If the class is not there.
pub fn begin(env: &mut Env<'_>) -> jni::errors::Result<()> {
    if SHELL.get().is_none() {
        let class = env.load_class(jni_str!("io.github.bernardokcosta.veyvox.Shell"))?;
        let class = env.new_global_ref(class)?;
        // Another thread was faster: it is the same class.
        let _ = SHELL.set(class);
    }
    Ok(())
}

/// Somebody hears what Java tells for as long as this exists.
#[derive(Debug)]
#[must_use = "nobody listens any more once it is dropped"]
pub struct Listening(u64);

impl Drop for Listening {
    fn drop(&mut self) {
        LISTENERS.lock().retain(|(number, _)| *number != self.0);
    }
}

/// Says who else hears what Java tells. That happens on a thread of Java, which must not wait.
pub fn listen(listener: impl Fn(&Told) + Send + Sync + 'static) -> Listening {
    let number = LAST.fetch_add(1, Ordering::Relaxed);
    LISTENERS.lock().push((number, Arc::new(listener)));
    Listening(number)
}

/// What a method of Java hands over. Nothing happens if nobody listens or it is not understood.
pub fn hear(words: &str) {
    match serde_json::from_str(words) {
        Ok(told) => {
            // One of them may want to stop listening while it hears this.
            let listeners: Vec<_> = LISTENERS.lock().iter().map(|(_, it)| it.clone()).collect();
            for listener in listeners {
                listener(&told);
            }
        }
        Err(error) => tracing::error!(%error, "Java said something else"),
    }
}

/// Asks Java and waits for the answer. `None` if there is none, which the log explains.
#[must_use]
pub fn ask<Answer: DeserializeOwned>(question: &Question<'_>) -> Option<Answer> {
    answered(question, None)
}

/// The same with something that Java shall draw on.
#[must_use]
pub fn ask_onto<Answer: DeserializeOwned>(
    question: &Question<'_>,
    canvas: &NativeWindow,
) -> Option<Answer> {
    answered(question, Some(canvas))
}

fn answered<Answer: DeserializeOwned>(
    question: &Question<'_>,
    canvas: Option<&NativeWindow>,
) -> Option<Answer> {
    let answer = said(question, canvas).and_then(|answer| {
        let answer = answer.as_deref().unwrap_or("null");
        Ok(serde_json::from_str(answer)?)
    });
    answer
        .inspect_err(|error| tracing::error!(%error, ?question, "no answer"))
        .ok()
}

/// Lets Java do something that has no answer.
pub fn order(order: &Question<'_>) {
    if let Err(error) = said(order, None) {
        tracing::error!(%error, ?order, "it was not done");
    }
}


fn said(
    question: &Question<'_>,
    canvas: Option<&NativeWindow>,
) -> Result<Option<String>, Trouble> {
    let shell = SHELL.get().ok_or(Trouble::TooEarly)?;
    let question = serde_json::to_string(question)?;
    let answer = JavaVM::singleton()?.attach_current_thread(|env| {
        let question = env.new_string(question)?;
        let canvas = match canvas {
            Some(canvas) => surface(env, canvas),
            None => JObject::null(),
        };
        let answer = env
            .call_static_method(
                shell,
                jni_str!("ask"),
                jni_sig!((question: java.lang.String, canvas: android.view.Surface) -> java.lang.String),
                &[JValue::Object(&question), JValue::Object(&canvas)],
            )?
            .l()?;
        if answer.is_null() {
            return Ok(None);
        }
        let answer = env.as_cast::<JString<'_>>(&answer)?.try_to_string(env)?;
        Ok::<_, jni::errors::Error>(Some(answer))
    })?;
    Ok(answer)
}

/// The object that Java has for something to draw on.
#[expect(unsafe_code, reason = "Rust knows it by its address only")]
fn surface<'local>(env: &mut Env<'local>, canvas: &NativeWindow) -> JObject<'local> {
    // SAFETY: the thread belongs to Java for as long as there is an `env`, and what comes back
    // is a new reference of its frame.
    unsafe {
        let surface = canvas.to_surface(env.get_raw().cast());
        JObject::from_raw(env, surface.cast())
    }
}
