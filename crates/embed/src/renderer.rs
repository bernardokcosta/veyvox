//! What our page and games can call, in the process that shows them.
//!
//! Our page gets `veyvox.say(speaker, json, bytes)` and sets `veyvox.hear(json, bytes)`.
//! Games get nothing but another `requestPointerLock`, see `page/grab.js`; whatever else
//! they want they say to our page, as in a browser.

use std::{cell::RefCell, collections::HashMap, ffi::c_int};

use cef::{
    Browser, CefString, DictionaryValue, Frame, ImplBinaryValue as _, ImplBrowser as _,
    ImplDictionaryValue as _, ImplFrame as _, ImplListValue as _, ImplProcessMessage as _,
    ImplRenderProcessHandler, ImplV8Context as _, ImplV8Handler, ImplV8Value as _, ProcessId,
    ProcessMessage, RenderProcessHandler, V8Context, V8Handler, V8Propertyattribute, V8Value,
    ValueType, WrapRenderProcessHandler, WrapV8Handler, binary_value_create,
    process_message_create, rc::Rc as _, v8_context_get_current_context,
    v8_value_create_array_buffer_with_copy, v8_value_create_function, v8_value_create_object,
    v8_value_create_string, wrap_render_process_handler, wrap_v8_handler,
};

use crate::text::read;

/// The messages between the processes. From our page, with who says it.
pub(crate) const SAY: &str = "say";
/// To our page.
pub(crate) const HEAR: &str = "hear";
/// From a game that wants the mouse, or does not want it any more.
pub(crate) const GRAB: &str = "grab";
/// To a game that does not have it any more.
pub(crate) const RELEASE: &str = "release";
/// Says in what a browser is made with that it shows a game.
pub(crate) const IS_GAME: &str = "game";

/// What our page finds.
const ENGINE: &str = "veyvox";
const GRAB_SCRIPT: &str = include_str!("page/grab.js");

/// A message to another process, with bytes if there are some.
pub(crate) fn message(name: &str, words: &[&str], bytes: Option<&[u8]>) -> Option<ProcessMessage> {
    let message = process_message_create(Some(&name.into()))?;
    let list = message.argument_list()?;
    for (at, word) in words.iter().enumerate() {
        list.set_string(at, Some(&(*word).into()));
    }
    match bytes {
        // CEF has no bytes that are none.
        Some([]) => {
            list.set_string(words.len(), Some(&"".into()));
        }
        Some(bytes) => {
            let mut value = binary_value_create(Some(bytes));
            list.set_binary(words.len(), value.as_mut());
        }
        None => {}
    }
    Some(message)
}

/// The bytes at a place of a message, if there are some.
pub(crate) fn bytes(message: &ProcessMessage, at: usize) -> Option<Vec<u8>> {
    let list = message.argument_list()?;
    if list.get_type(at) == ValueType::STRING {
        return Some(Vec::new());
    }
    let value = list.binary(at)?;
    let mut bytes = vec![0; value.size()];
    value.data(Some(&mut bytes), 0);
    Some(bytes)
}

thread_local! {
    /// The browsers that show a game, by their number.
    static GAMES: RefCell<HashMap<c_int, bool>> = RefCell::default();
    /// What takes the mouse from a game again, by the name of its frame.
    static HOLDERS: RefCell<HashMap<String, (V8Context, V8Value)>> = RefCell::default();
}

wrap_render_process_handler! {
    pub(crate) struct Renderer;

    impl RenderProcessHandler {
        fn on_browser_created(
            &self,
            browser: Option<&mut Browser>,
            extra_info: Option<&mut DictionaryValue>,
        ) {
            if let (Some(browser), Some(info)) = (browser, extra_info) {
                let is_game = info.bool(Some(&IS_GAME.into())) == 1;
                GAMES.with_borrow_mut(|games| games.insert(browser.identifier(), is_game));
            }
        }

        fn on_browser_destroyed(&self, browser: Option<&mut Browser>) {
            if let Some(browser) = browser {
                GAMES.with_borrow_mut(|games| games.remove(&browser.identifier()));
            }
        }

        fn on_context_created(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            context: Option<&mut V8Context>,
        ) {
            let (Some(browser), Some(frame), Some(context)) = (browser, frame, context) else {
                return;
            };
            let is_game = GAMES
                .with_borrow(|games| games.get(&browser.identifier()).copied())
                .unwrap_or(false);
            if frame.is_main() == 1 {
                give_engine(context);
            } else if is_game {
                give_grab(frame, context);
            }
        }

        fn on_context_released(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _context: Option<&mut V8Context>,
        ) {
            if let Some(frame) = frame {
                let name = read(&frame.identifier());
                HOLDERS.with_borrow_mut(|holders| holders.remove(&name));
            }
        }

        fn on_process_message_received(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _source_process: ProcessId,
            message: Option<&mut ProcessMessage>,
        ) -> c_int {
            let (Some(frame), Some(message)) = (frame, message) else {
                return 0;
            };
            match read(&message.name()).as_str() {
                HEAR => tell(frame, message),
                RELEASE => release(frame),
                _ => return 0,
            }
            1
        }
    }
}

/// Lets our page talk to the engine.
fn give_engine(context: &V8Context) {
    let made = || {
        let mut engine = v8_value_create_object(None, None)?;
        let name = CefString::from(SAY);
        let mut say = v8_value_create_function(Some(&name), Some(&mut Say::new()))?;
        engine.set_value_bykey(Some(&name), Some(&mut say), V8Propertyattribute::default());
        context.global()?.set_value_bykey(
            Some(&ENGINE.into()),
            Some(&mut engine),
            V8Propertyattribute::default(),
        );
        Some(())
    };
    if made().is_none() {
        tracing::error!("our page cannot talk to the engine");
    }
}

/// Lets a game take the mouse.
fn give_grab(frame: &Frame, context: &V8Context) {
    let mut made = None;
    let mut problem = None;
    context.eval(
        Some(&GRAB_SCRIPT.into()),
        Some(&"".into()),
        1,
        Some(&mut made),
        Some(&mut problem),
    );
    let release = made.and_then(|made| {
        let grab = v8_value_create_function(Some(&GRAB.into()), Some(&mut Grab::new()));
        made.execute_function(None, Some(&[grab]))
    });
    if let Some(release) = release {
        let kept = (context.clone(), release);
        HOLDERS.with_borrow_mut(|holders| holders.insert(read(&frame.identifier()), kept));
    } else {
        tracing::error!("a game cannot take the mouse");
    }
}

/// Hands a message to our page.
fn tell(frame: &Frame, message: &ProcessMessage) {
    let Some(context) = frame.v8_context() else {
        return;
    };
    if context.enter() == 0 {
        return;
    }
    let done = || {
        let engine = context.global()?.value_bykey(Some(&ENGINE.into()))?;
        let hear = engine.value_bykey(Some(&HEAR.into()))?;
        let json = message.argument_list()?.string(0);
        let json = v8_value_create_string(Some(&CefString::from(&json)));
        let bytes = bytes(message, 1).and_then(|mut bytes| {
            let length = bytes.len();
            v8_value_create_array_buffer_with_copy(bytes.as_mut_ptr(), length)
        });
        let has_bytes = bytes.is_some();
        let words = [json, bytes];
        let words = if has_bytes { &words[..] } else { &words[..1] };
        hear.execute_function(None, Some(words))
    };
    if done().is_none() {
        tracing::warn!("our page does not listen");
    }
    context.exit();
}

/// Takes the mouse from a game.
fn release(frame: &Frame) {
    let name = read(&frame.identifier());
    let holder = HOLDERS.with_borrow(|holders| holders.get(&name).cloned());
    if let Some((mut context, release)) = holder {
        release.execute_function_with_context(Some(&mut context), None, Some(&[]));
    }
}

/// Says something to the first process, from the page that runs right now.
fn send(name: &str, words: &[&str], bytes: Option<&[u8]>) {
    let frame = v8_context_get_current_context().and_then(|context| context.frame());
    if let (Some(frame), Some(mut message)) = (frame, message(name, words, bytes)) {
        frame.send_process_message(ProcessId::BROWSER, Some(&mut message));
    }
}

fn word(arguments: &[Option<V8Value>], at: usize) -> Option<String> {
    let value = arguments.get(at)?.as_ref()?;
    (value.is_string() == 1).then(|| read(&value.string_value()))
}

wrap_v8_handler! {
    struct Say;

    impl V8Handler {
        fn execute(
            &self,
            _name: Option<&CefString>,
            _object: Option<&mut V8Value>,
            arguments: Option<&[Option<V8Value>]>,
            _retval: Option<&mut Option<V8Value>>,
            _exception: Option<&mut CefString>,
        ) -> c_int {
            let arguments = arguments.unwrap_or_default();
            if let (Some(speaker), Some(json)) = (word(arguments, 0), word(arguments, 1)) {
                let bytes = arguments.get(2).and_then(Option::as_ref).and_then(buffer);
                send(SAY, &[&speaker, &json], bytes.as_deref());
            }
            1
        }
    }
}

wrap_v8_handler! {
    struct Grab;

    impl V8Handler {
        fn execute(
            &self,
            _name: Option<&CefString>,
            _object: Option<&mut V8Value>,
            arguments: Option<&[Option<V8Value>]>,
            _retval: Option<&mut Option<V8Value>>,
            _exception: Option<&mut CefString>,
        ) -> c_int {
            let is_wanted = arguments
                .and_then(|arguments| arguments.first()?.as_ref())
                .is_some_and(|it| it.bool_value() == 1);
            send(GRAB, &[if is_wanted { "yes" } else { "no" }], None);
            1
        }
    }
}

/// What is in an `ArrayBuffer`.
#[expect(unsafe_code, reason = "CEF gives the bytes as a pointer")]
fn buffer(value: &V8Value) -> Option<Vec<u8>> {
    if value.is_array_buffer() == 0 {
        return None;
    }
    let length = value.array_buffer_byte_length();
    let from = value.array_buffer_data().cast::<u8>();
    if length == 0 || from.is_null() {
        return Some(Vec::new());
    }
    // SAFETY: the buffer has that many bytes, and no script runs that could take it away
    // before they are copied.
    Some(unsafe { std::slice::from_raw_parts(from, length) }.to_vec())
}
