//! What the page and the worker of a game send each other, and what games send.

use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{
    MessagePort,
    js_sys::{Array, ArrayBuffer, JSON, Object, Reflect, Uint8Array},
};

/// Messages this long say nothing a game needs, in letters as JavaScript counts them.
const LONGEST: u32 = 1024 * 1024;

/// What a [`Parcel`] is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum About {
    /// To the page: the worker listens.
    Ready,
    /// To the worker: a game begins, a `GamePage`.
    Start,
    /// To the worker: a game said this.
    Game,
    /// To the worker: the scripts of the page said this.
    Page,
    /// To the worker: a `PageOrder` about the game.
    Order,
    /// To the worker: the game is over.
    End,
    /// To the page: a `ToPage`.
    ToPage,
    /// To the page: a `Wish`.
    Wish,
}

impl About {
    const ALL: [(Self, &'static str); 8] = [
        (Self::Ready, "ready"),
        (Self::Start, "start"),
        (Self::Game, "game"),
        (Self::Page, "page"),
        (Self::Order, "order"),
        (Self::End, "end"),
        (Self::ToPage, "to_page"),
        (Self::Wish, "wish"),
    ];

    /// `game` and `page` are how `bridge.js` names who speaks.
    pub(super) fn read(name: &str) -> Option<Self> {
        let mut all = Self::ALL.into_iter();
        all.find_map(|(about, it)| (it == name).then_some(about))
    }

    fn name(self) -> &'static str {
        let mut all = Self::ALL.into_iter();
        all.find_map(|(about, name)| (about == self).then_some(name))
            .unwrap_or_default()
    }
}

/// Something that is said between the page and the worker of a game.
pub(super) struct Parcel {
    pub(super) about: About,
    pub(super) json: String,
    pub(super) bytes: Option<Vec<u8>>,
    pub(super) port: Option<MessagePort>,
}

impl Parcel {
    pub(super) const fn new(about: About, json: String) -> Self {
        Self {
            about,
            json,
            bytes: None,
            port: None,
        }
    }

    pub(super) fn read(value: &JsValue) -> Option<Self> {
        let parts = value.dyn_ref::<Array>()?;
        Some(Self {
            about: About::read(&parts.get(0).as_string()?)?,
            json: parts.get(1).as_string()?,
            bytes: bytes_of(&parts.get(2)),
            port: parts.get(3).dyn_into().ok(),
        })
    }

    /// It as a value that can be sent, and what goes over whole instead of as a copy.
    pub(super) fn write(self) -> (Array, Array) {
        let transferred = Array::new();
        let bytes = self.bytes.map_or(JsValue::NULL, |bytes| {
            let buffer = Uint8Array::from(bytes.as_slice()).buffer();
            transferred.push(&buffer);
            buffer.into()
        });
        let port = self.port.map_or(JsValue::NULL, |port| {
            transferred.push(&port);
            port.into()
        });
        let parts = Array::of4(&self.about.name().into(), &self.json.into(), &bytes, &port);
        (parts, transferred)
    }
}

/// The bytes of something that is nothing else.
pub(super) fn bytes_of(value: &JsValue) -> Option<Vec<u8>> {
    if let Some(buffer) = value.dyn_ref::<ArrayBuffer>() {
        return Some(Uint8Array::new(buffer).to_vec());
    }
    if !ArrayBuffer::is_view(value) {
        return None;
    }
    let buffer = Reflect::get(value, &"buffer".into()).ok()?;
    let (start, length) = (number(value, "byteOffset")?, number(value, "byteLength")?);
    Some(Uint8Array::new_with_byte_offset_and_length(&buffer, start, length).to_vec())
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "it counts bytes"
)]
fn number(value: &JsValue, name: &str) -> Option<u32> {
    let number = Reflect::get(value, &name.into()).ok()?.as_f64()?;
    Some(number as u32)
}

/// What a game said, as JSON, with its bytes beside. `None` for what says nothing.
pub(super) fn read_game(message: &JsValue) -> Option<(String, Option<Vec<u8>>)> {
    if !message.is_object() {
        return None;
    }
    let data = JsValue::from("data");
    let bytes = bytes_of(&Reflect::get(message, &data).ok()?);
    let json = if bytes.is_some() {
        let rest = Object::assign(&Object::new(), message.unchecked_ref());
        Reflect::delete_property(&rest, &data).ok()?;
        JSON::stringify(&rest).ok()?
    } else {
        JSON::stringify(message).ok()?
    };
    // Something that JSON does not know has no text.
    (!json.is_falsy() && json.length() <= LONGEST).then(|| (json.into(), bytes))
}

/// The message for a game in a `ToPage::Pass`, and what goes over whole.
pub(super) fn write_game(json: &str, bytes: Option<Vec<u8>>) -> Result<(JsValue, Array), JsValue> {
    let message = Reflect::get(&JSON::parse(json)?, &"message".into())?;
    let transferred = Array::new();
    if let Some(bytes) = bytes {
        let buffer = Uint8Array::from(bytes.as_slice()).buffer();
        Reflect::set(&message, &"data".into(), &buffer)?;
        transferred.push(&buffer);
    }
    Ok((message, transferred))
}
