//! What Java calls: the methods of `Shell.java` that say `native`. None of them waits, but for
//! [`hidden`].

#![expect(
    clippy::needless_pass_by_value,
    clippy::too_many_arguments,
    clippy::unnecessary_wraps,
    reason = "`native_method` calls them so"
)]

use std::{
    path::PathBuf,
    sync::{Arc, OnceLock, mpsc::sync_channel},
    thread,
    time::Duration,
};

use jni::{
    Env, NativeMethod,
    errors::Result,
    native_method,
    objects::{JByteArray, JClass, JObject, JString},
    sys::{jboolean, jfloat, jint},
};
use ndk::native_window::NativeWindow;
use veyvox_java::{Told, bridge};
use veyvox_native::troubles;
use veyvox_ui::Call;

use crate::{
    app, closed,
    keys::Key,
    log, notices,
    phone::System,
    push, spoken,
    window::{Edit, Event, Finger, Gesture, Loop, Shared},
};

/// How long Java waits until nobody draws any more. After that Android ends the app anyway.
const PATIENCE: Duration = Duration::from_secs(4);
/// The page lays itself out with calls inside of calls, as deep as it is.
const STACK: usize = 8 << 20;

/// The window of the app, from its start to its end.
static WINDOW: OnceLock<Arc<Shared>> = OnceLock::new();

/// Each of them is found by its name in the library.
const _: [NativeMethod; 21] = [
    native_method! { java_type = "io.github.bernardokcosta.veyvox.Shell",
    static extern fn begin(folder: JString, spare: JString, density: jfloat) },
    native_method! { java_type = "io.github.bernardokcosta.veyvox.Shell",
    static extern fn shown(canvas: android.view.Surface, width: jint, height: jint) },
    native_method! { java_type = "io.github.bernardokcosta.veyvox.Shell",
    static extern fn resized(width: jint, height: jint) },
    native_method! { java_type = "io.github.bernardokcosta.veyvox.Shell",
    static extern fn hidden() },
    native_method! { java_type = "io.github.bernardokcosta.veyvox.Shell",
    static extern fn finger(gesture: jint, id: jint, mouse: jint, x: jfloat, y: jfloat, pressure: jfloat) },
    native_method! { java_type = "io.github.bernardokcosta.veyvox.Shell",
    static extern fn wheel(x: jfloat, y: jfloat, across: jfloat, down: jfloat) },
    native_method! { java_type = "io.github.bernardokcosta.veyvox.Shell",
    static extern fn key(is_down: jboolean, code: jint, letter: jint, modifiers: jint, is_repeated: jboolean) },
    native_method! { java_type = "io.github.bernardokcosta.veyvox.Shell",
    static extern fn edit(round: jint, text: JString, start: jint, end: jint) },
    native_method! { java_type = "io.github.bernardokcosta.veyvox.Shell",
    static extern fn covered(height: jint) },
    native_method! { java_type = "io.github.bernardokcosta.veyvox.Shell",
    static extern fn density(scale: jfloat) },
    native_method! { java_type = "io.github.bernardokcosta.veyvox.Shell",
    static extern fn focus(has_focus: jboolean) },
    native_method! { java_type = "io.github.bernardokcosta.veyvox.Shell",
    static extern fn tell(words: JString) },
    native_method! { java_type = "io.github.bernardokcosta.veyvox.Shell",
    static extern fn receive(token: JString, sealed: [jbyte]) },
    native_method! { java_type = "io.github.bernardokcosta.veyvox.Shell",
    static extern fn press(words: JString) -> jboolean },
    native_method! { java_type = "io.github.bernardokcosta.veyvox.Shell",
    static extern fn spoken(view: android.view.View, number: jint)
        -> android.view.accessibility.AccessibilityNodeInfo },
    native_method! { java_type = "io.github.bernardokcosta.veyvox.Shell",
    static extern fn spoken_focus(view: android.view.View, kind: jint)
        -> android.view.accessibility.AccessibilityNodeInfo },
    native_method! { java_type = "io.github.bernardokcosta.veyvox.Shell",
    static extern fn spoken_act(view: android.view.View, number: jint, action: jint, more: android.os.Bundle)
        -> jboolean },
    native_method! { java_type = "io.github.bernardokcosta.veyvox.Shell",
    static extern fn spoken_hover(view: android.view.View, action: jint, x: jfloat, y: jfloat)
        -> jboolean },
    native_method! { java_type = "io.github.bernardokcosta.veyvox.Shell",
    static extern fn spoken_changed(view: android.view.View) },
    native_method! { java_type = "io.github.bernardokcosta.veyvox.Shell",
    static extern fn spoken_over() },
    native_method! { java_type = "io.github.bernardokcosta.veyvox.Shell",
    static extern fn spoken_frame(color: jint, width: jint) },
];

fn put(event: Event) {
    if let Some(window) = WINDOW.get() {
        window.queue.push(event);
    }
}

fn length(pixels: jint) -> u32 {
    u32::try_from(pixels).unwrap_or(0)
}

/// Java calls this once, before everything else.
fn begin(
    env: &mut Env<'_>,
    _: JClass<'_>,
    folder: JString<'_>,
    spare: JString<'_>,
    density: jfloat,
) -> Result<()> {
    log::begin();
    bridge::begin(env)?;
    spoken::begin();
    let folder = PathBuf::from(folder.try_to_string(env)?);
    let spare = PathBuf::from(spare.try_to_string(env)?);
    troubles::keep_crashes(&folder);
    let (window, shared) = Loop::new();
    shared.queue.push(Event::Density(density.into()));
    if WINDOW.set(shared).is_err() {
        tracing::error!("the app began twice");
        return Ok(());
    }
    // Java tells how the phone looks right after this.
    let system = System::new();
    let thread = thread::Builder::new()
        .name("page".into())
        .stack_size(STACK)
        .spawn(move || {
            if let Err(error) = app::run(&window, system, &folder, &spare) {
                tracing::error!(?error, "the app cannot run");
            }
        });
    if let Err(error) = thread {
        tracing::error!(%error, "nobody draws");
    }
    Ok(())
}

fn shown(
    env: &mut Env<'_>,
    _: JClass<'_>,
    canvas: JObject<'_>,
    width: jint,
    height: jint,
) -> Result<()> {
    #[expect(unsafe_code, reason = "Rust knows it by its address only")]
    // SAFETY: both come from the call of Java that is going on.
    let canvas =
        unsafe { NativeWindow::from_surface(env.get_raw().cast(), canvas.as_raw().cast()) };
    if let Some(canvas) = canvas {
        put(Event::Shown(canvas, (length(width), length(height))));
    } else {
        tracing::error!("there is nothing to draw on");
    }
    Ok(())
}

fn resized(_: &mut Env<'_>, _: JClass<'_>, width: jint, height: jint) -> Result<()> {
    put(Event::Resized(length(width), length(height)));
    Ok(())
}

/// Comes back when nobody draws any more: Java takes the window away then.
fn hidden(_: &mut Env<'_>, _: JClass<'_>) -> Result<()> {
    let (done, is_done) = sync_channel(1);
    put(Event::Hidden(done));
    if is_done.recv_timeout(PATIENCE).is_err() {
        tracing::error!("somebody may still draw");
    }
    Ok(())
}

/// `mouse` is 0 for a finger, and else which button of a mouse it is about, or 3 for none.
fn finger(
    _: &mut Env<'_>,
    _: JClass<'_>,
    gesture: jint,
    id: jint,
    mouse: jint,
    x: jfloat,
    y: jfloat,
    pressure: jfloat,
) -> Result<()> {
    let gesture = match gesture {
        0 => Gesture::Down,
        1 => Gesture::Move,
        2 => Gesture::Up,
        4 => Gesture::First,
        5 => Gesture::Again,
        _ => Gesture::Cancel,
    };
    put(Event::Finger(Finger {
        gesture,
        id,
        is_mouse: mouse != 0,
        is_second: mouse == 2,
        x,
        y,
        pressure,
    }));
    Ok(())
}

fn wheel(
    _: &mut Env<'_>,
    _: JClass<'_>,
    x: jfloat,
    y: jfloat,
    across: jfloat,
    down: jfloat,
) -> Result<()> {
    put(Event::Wheel { x, y, across, down });
    Ok(())
}

fn key(
    _: &mut Env<'_>,
    _: JClass<'_>,
    is_down: jboolean,
    code: jint,
    letter: jint,
    modifiers: jint,
    is_repeated: jboolean,
) -> Result<()> {
    put(Event::Key(Key {
        is_down,
        code,
        // An accent that waits for its letter has the first bit set, and is none.
        text: u32::try_from(letter)
            .ok()
            .and_then(char::from_u32)
            .filter(|it| *it != '\0'),
        modifiers,
        is_repeated,
    }));
    Ok(())
}

fn edit(
    env: &mut Env<'_>,
    _: JClass<'_>,
    round: jint,
    text: JString<'_>,
    start: jint,
    end: jint,
) -> Result<()> {
    let place = |at| usize::try_from(at).unwrap_or(0);
    put(Event::Edit(Edit {
        round,
        text: text.try_to_string(env)?,
        selection: (place(start), place(end)),
    }));
    Ok(())
}

fn covered(_: &mut Env<'_>, _: JClass<'_>, height: jint) -> Result<()> {
    put(Event::Covered(length(height)));
    Ok(())
}

/// How many pixels of the screen one of the page is.
fn density(_: &mut Env<'_>, _: JClass<'_>, scale: jfloat) -> Result<()> {
    put(Event::Density(scale.into()));
    Ok(())
}

fn focus(_: &mut Env<'_>, _: JClass<'_>, has_focus: jboolean) -> Result<()> {
    put(Event::Focus(has_focus));
    Ok(())
}

fn tell(env: &mut Env<'_>, _: JClass<'_>, words: JString<'_>) -> Result<()> {
    bridge::hear(&words.try_to_string(env)?);
    Ok(())
}

/// Something was delivered while nobody looks at the app, which may not have begun. Java calls
/// it from a thread that can wait.
fn receive(
    env: &mut Env<'_>,
    _: JClass<'_>,
    token: JString<'_>,
    sealed: JByteArray<'_>,
) -> Result<()> {
    log::begin();
    bridge::begin(env)?;
    let token = token.try_to_string(env)?;
    push::receive(&token, &env.convert_byte_array(&sealed)?);
    Ok(())
}

/// Somebody pressed something on a notification, and nobody sees the app. Whether it was done.
/// The words are those of [`Told::Pressed`], and Java waits as above.
fn press(env: &mut Env<'_>, _: JClass<'_>, words: JString<'_>) -> Result<jboolean> {
    log::begin();
    bridge::begin(env)?;
    let words = words.try_to_string(env)?;
    let Ok(Told::Pressed {
        button,
        about,
        text,
    }) = serde_json::from_str(&words)
    else {
        return Ok(false);
    };
    let Some(Call::Pressed(press)) = notices::pressed(button, &about, &text) else {
        return Ok(false);
    };
    Ok(closed::act(&press))
}

fn ask_page(wish: accesskit_xplat::WindowEvent) {
    put(Event::Spoken(Arc::new(wish)));
}

/// See [`spoken::node`]. The methods below are for whoever reads the page aloud.
fn spoken<'local>(
    env: &mut Env<'local>,
    _: JClass<'local>,
    view: JObject<'local>,
    number: jint,
) -> Result<JObject<'local>> {
    spoken::node(env, &view, number, &ask_page)
}

fn spoken_focus<'local>(
    env: &mut Env<'local>,
    _: JClass<'local>,
    view: JObject<'local>,
    kind: jint,
) -> Result<JObject<'local>> {
    spoken::focus(env, &view, kind, &ask_page)
}

fn spoken_act(
    env: &mut Env<'_>,
    _: JClass<'_>,
    view: JObject<'_>,
    number: jint,
    action: jint,
    more: JObject<'_>,
) -> Result<jboolean> {
    spoken::act(env, &view, number, action, &more, &ask_page)
}

fn spoken_hover(
    env: &mut Env<'_>,
    _: JClass<'_>,
    view: JObject<'_>,
    action: jint,
    x: jfloat,
    y: jfloat,
) -> Result<jboolean> {
    spoken::hover(env, &view, action, (x, y), &ask_page)
}

fn spoken_changed(env: &mut Env<'_>, _: JClass<'_>, view: JObject<'_>) -> Result<()> {
    spoken::tell(env, &view)
}

fn spoken_over(_: &mut Env<'_>, _: JClass<'_>) -> Result<()> {
    spoken::end();
    Ok(())
}

fn spoken_frame(_: &mut Env<'_>, _: JClass<'_>, color: jint, width: jint) -> Result<()> {
    spoken::draw_as(color, width);
    Ok(())
}

/// Where an app of the kind begins that `winit` knows by itself. It is among the crates that
/// draw the page, and the library cannot be loaded without this. Nobody calls it.
#[expect(unsafe_code, reason = "the library has to export it by this name")]
#[unsafe(no_mangle)]
extern "C" fn android_main() {}
