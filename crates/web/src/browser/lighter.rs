//! Makes films lighter with the codecs of the browser. One that has none sends them as they
//! are.

use std::{cell::RefCell, rc::Rc, time::Duration};

use tokio::sync::Notify;
use veyvox_client::time::sleep;
use veyvox_film::{
    Codec, Colours, Film, HEAVY, LARGEST, Piece, Plan, Problem, Track, Units, Writer, Written,
    mp4::{self, Search},
};
use veyvox_ui::Percent;
use wasm_bindgen::{JsCast as _, JsValue, closure::Closure, prelude::wasm_bindgen};
use web_sys::{
    Blob, File, FilePropertyBag,
    js_sys::{Array, Function, Object, Promise, Reflect, Uint8Array},
};

use super::{done, files};
use crate::pictures::renamed;

/// As much of the file as is read in one go.
const WINDOW: u64 = 4 * 1024 * 1024;
/// How much of the new film waits before the browser gets it.
const PART: usize = 1024 * 1024;
/// Pictures on their way. A decoder keeps some until it knows which is next.
const MOST_INSIDE: usize = 24;
/// How long nothing may happen.
const PATIENCE: Duration = Duration::from_secs(10);
/// How often there is a picture from which somebody can go on who jumps to it, in microseconds.
const KEY_EVERY_US: f64 = 4_000_000.0;
/// The encoders to ask for, the best first. The last two digits allow 1080p.
const ENCODERS: [&str; 3] = ["avc1.640028", "avc1.4d0028", "avc1.42e028"];
const KIND: &str = "video/mp4";

/// `WebCodecs`, as far as it is needed. Not every browser has it.
#[wasm_bindgen]
extern "C" {
    type Decoder;

    #[wasm_bindgen(constructor, js_class = "VideoDecoder", catch)]
    fn new(ends: &Object) -> Result<Decoder, JsValue>;
    #[wasm_bindgen(static_method_of = Decoder, js_class = "VideoDecoder", js_name = "isConfigSupported", catch)]
    fn knows(config: &Object) -> Result<Promise, JsValue>;
    #[wasm_bindgen(method, catch)]
    fn configure(this: &Decoder, config: &Object) -> Result<(), JsValue>;
    #[wasm_bindgen(method, catch)]
    fn decode(this: &Decoder, piece: &Encoded) -> Result<(), JsValue>;
    #[wasm_bindgen(method, catch)]
    fn flush(this: &Decoder) -> Result<Promise, JsValue>;
    #[wasm_bindgen(method, catch)]
    fn close(this: &Decoder) -> Result<(), JsValue>;

    type Encoder;

    #[wasm_bindgen(constructor, js_class = "VideoEncoder", catch)]
    fn new(ends: &Object) -> Result<Encoder, JsValue>;
    #[wasm_bindgen(static_method_of = Encoder, js_class = "VideoEncoder", js_name = "isConfigSupported", catch)]
    fn knows(config: &Object) -> Result<Promise, JsValue>;
    #[wasm_bindgen(method, catch)]
    fn configure(this: &Encoder, config: &Object) -> Result<(), JsValue>;
    #[wasm_bindgen(method, catch)]
    fn encode(this: &Encoder, frame: &Frame, how: &Object) -> Result<(), JsValue>;
    #[wasm_bindgen(method, catch)]
    fn flush(this: &Encoder) -> Result<Promise, JsValue>;
    #[wasm_bindgen(method, catch)]
    fn close(this: &Encoder) -> Result<(), JsValue>;

    type Encoded;

    #[wasm_bindgen(constructor, js_class = "EncodedVideoChunk", catch)]
    fn new(about: &Object) -> Result<Encoded, JsValue>;
    #[wasm_bindgen(method, getter)]
    fn timestamp(this: &Encoded) -> f64;
    #[wasm_bindgen(method, getter, js_name = "byteLength")]
    fn length(this: &Encoded) -> u32;
    #[wasm_bindgen(method, getter, js_name = "type")]
    fn kind(this: &Encoded) -> String;
    #[wasm_bindgen(method, js_name = "copyTo", catch)]
    fn copy_to(this: &Encoded, to: &Uint8Array) -> Result<(), JsValue>;

    type Frame;

    #[wasm_bindgen(method, getter)]
    fn timestamp(this: &Frame) -> f64;
    #[wasm_bindgen(method, getter, js_name = "colorSpace")]
    fn colours(this: &Frame) -> JsValue;
    #[wasm_bindgen(method)]
    fn close(this: &Frame);
}

/// Why a film stays as it is, for whoever looks for it.
struct Left(String);

impl From<JsValue> for Left {
    fn from(problem: JsValue) -> Self {
        Self(format!("{problem:?}"))
    }
}

impl From<Problem> for Left {
    fn from(problem: Problem) -> Self {
        Self(problem.to_string())
    }
}

impl From<&str> for Left {
    fn from(problem: &str) -> Self {
        Self(problem.to_owned())
    }
}

/// A film that is better sent instead of this one, if there can be one.
pub(super) async fn film(name: &str, source: &Blob, percent: &Percent) -> Option<File> {
    let bytes = files::size(source);
    let is_one = source.type_().starts_with("video/");
    let has_codecs = ["VideoDecoder", "VideoEncoder"].into_iter().all(|name| {
        let found = web_sys::window().map(|window| Reflect::get(&window, &name.into()));
        matches!(found, Some(Ok(found)) if found.is_function())
    });
    if !is_one || !has_codecs || !(HEAVY..=LARGEST).contains(&bytes) {
        return None;
    }
    percent(0);
    match lighter(name, source, bytes, percent).await {
        Ok(film) => Some(film),
        Err(Left(problem)) => {
            tracing::info!(problem, "a film stays as it is");
            None
        }
    }
}

async fn lighter(name: &str, source: &Blob, bytes: u64, percent: &Percent) -> Result<File, Left> {
    let film = index(source, bytes).await?;
    let config = film.pictures.config().ok_or("nobody decodes it")?;
    let times = film.pictures.pieces.iter();
    let times = times.map(|piece| film.pictures.at_us(piece));
    let length_us = times.max().unwrap_or(0);
    let plan = Plan::new(bytes, config.size, length_us).ok_or("it is light already")?;

    let decodes = object(&[
        ("codec", config.codec.as_str().into()),
        (
            "description",
            Uint8Array::from(&config.description[..]).into(),
        ),
        ("codedWidth", config.size.0.into()),
        ("codedHeight", config.size.1.into()),
    ])?;
    if !is_supported(Decoder::knows(&decodes)?).await? {
        return Err("this browser does not decode it".into());
    }
    let rate = as_number(film.pictures.pieces.len()) * 1_000_000.0 / number(length_us.max(1));
    let encodes = encoder_for(plan, rate).await?;

    let work = Work::open(&film, plan, &decodes, &encodes)?;
    let mut pictures = Window::new(source, bytes);
    let mut sound = Window::new(source, bytes);
    let mut said = 0;
    for piece in &film.pictures.pieces {
        work.has_room().await?;
        work.keep_sound(&film, &mut sound).await?;
        let at_us = film.pictures.at_us(piece);
        work.decode(at_us, piece, pictures.read(piece).await?)?;
        let now = (at_us.max(0) * 99 / length_us.max(1)).min(99);
        let now = u8::try_from(now).unwrap_or(0);
        if now > said {
            said = now;
            percent(now);
        }
        if !Plan::is_worth_it(bytes, work.length()) {
            return Err("it does not get lighter".into());
        }
    }
    work.end().await?;
    work.keep_sound(&film, &mut sound).await?;
    let new = work.finish(plan, name)?;
    if !Plan::is_worth_it(bytes, files::size(&new)) {
        return Err("it does not get lighter".into());
    }
    percent(100);
    Ok(new)
}

async fn index(source: &Blob, bytes: u64) -> Result<Film, Left> {
    let mut search = Search::new(bytes);
    loop {
        let head = part(source, search.place(), mp4::HEAD as u64).await?;
        let head = head.try_into().map_err(|_| "the file ends in the middle")?;
        if let Some(length) = search.look(&head)? {
            let index = part(source, search.place(), length as u64).await?;
            return Ok(mp4::film(&index)?);
        }
    }
}

async fn part(source: &Blob, place: u64, length: u64) -> Result<Vec<u8>, JsValue> {
    let (start, end) = (number_of(place), number_of(place + length));
    files::bytes(&source.slice_with_f64_and_f64(start, end)?).await
}

#[expect(
    clippy::cast_precision_loss,
    reason = "browsers count everything in numbers with a point"
)]
fn number(value: i64) -> f64 {
    value as f64
}

fn number_of(value: u64) -> f64 {
    number(i64::try_from(value).unwrap_or(i64::MAX))
}

fn as_number(value: usize) -> f64 {
    number_of(value as u64)
}

fn object(entries: &[(&str, JsValue)]) -> Result<Object, JsValue> {
    let object = Object::new();
    for (name, value) in entries {
        Reflect::set(&object, &(*name).into(), value)?;
    }
    Ok(object)
}

async fn is_supported(answer: Promise) -> Result<bool, JsValue> {
    let answer = done(answer).await?;
    Ok(Reflect::get(&answer, &"supported".into())?.is_truthy())
}

/// The first encoder that this browser has.
async fn encoder_for(plan: Plan, rate: f64) -> Result<Object, Left> {
    let marks = object(&[("format", "annexb".into())])?;
    for codec in ENCODERS {
        let config = object(&[
            ("codec", codec.into()),
            ("width", plan.size.0.into()),
            ("height", plan.size.1.into()),
            ("bitrate", plan.bitrate.into()),
            ("framerate", rate.clamp(1.0, 240.0).into()),
            ("avc", (&marks).into()),
        ])?;
        if is_supported(Encoder::knows(&config)?).await? {
            return Ok(config);
        }
    }
    Err("this browser does not encode it".into())
}

/// A part of a file that is in memory, since pieces are next to each other.
struct Window<'a> {
    source: &'a Blob,
    length: u64,
    start: u64,
    bytes: Vec<u8>,
}

impl<'a> Window<'a> {
    const fn new(source: &'a Blob, length: u64) -> Self {
        Self {
            source,
            length,
            start: 0,
            bytes: Vec::new(),
        }
    }

    async fn read(&mut self, piece: &Piece) -> Result<&[u8], Left> {
        let end = piece.place + u64::from(piece.length);
        if end > self.length {
            return Err("the file ends in the middle".into());
        }
        if piece.place < self.start || end > self.start + self.bytes.len() as u64 {
            let length = WINDOW.max(piece.length.into());
            self.bytes = part(self.source, piece.place, length).await?;
            self.start = piece.place;
        }
        let start = usize::try_from(piece.place - self.start).unwrap_or(usize::MAX);
        let own = self.bytes.get(start..);
        let own = own.and_then(|own| own.get(..piece.length as usize));
        own.ok_or_else(|| "the file ends in the middle".into())
    }
}

/// What is known while pictures come and go.
struct State {
    writer: Writer,
    units: Units,
    colours: Option<Colours>,
    /// Pictures that were given and did not come out yet.
    inside: usize,
    /// When there was the last key picture, and when the last one that came out.
    key_us: Option<f64>,
    last_us: Option<f64>,
    /// How many pieces of the sound are in the film.
    sounds: usize,
    /// What the browser has of the film, and what it gets next.
    parts: Array,
    next: Vec<u8>,
    problem: Option<Left>,
}

impl State {
    fn add(&mut self, bytes: &[u8]) {
        self.next.extend_from_slice(bytes);
        if self.next.len() >= PART {
            self.pass_on();
        }
    }

    fn pass_on(&mut self) {
        self.parts.push(&Uint8Array::from(&self.next[..]));
        self.next.clear();
    }

    /// A picture was decoded. Gives how it is encoded, if it is seen at all.
    fn decoded(&mut self, frame: &Frame) -> Result<Option<Object>, Left> {
        let at_us = frame.timestamp();
        if at_us < 0.0 {
            self.inside = self.inside.saturating_sub(1);
            return Ok(None);
        }
        if self.colours.is_none() {
            self.colours = Some(colours(&frame.colours())?);
        }
        let is_key = self
            .key_us
            .is_none_or(|key_us| at_us >= key_us + KEY_EVERY_US);
        if is_key {
            self.key_us = Some(at_us);
        }
        Ok(Some(object(&[("keyFrame", is_key.into())])?))
    }

    fn encoded(&mut self, picture: &Encoded, about: &JsValue) -> Result<(), Left> {
        self.inside = self.inside.saturating_sub(1);
        let at_us = picture.timestamp();
        if self.last_us.is_some_and(|last_us| at_us <= last_us) {
            return Err("the pictures come in another order".into());
        }
        self.last_us = Some(at_us);
        // The encoder knows best how it wrote the colours.
        let own = Reflect::get(about, &"decoderConfig".into());
        let own = own.and_then(|own| Reflect::get(&own, &"colorSpace".into()));
        if let Ok(own) = own
            && own.is_object()
        {
            self.colours = Some(colours(&own)?);
        }

        let bytes = Uint8Array::new_with_length(picture.length());
        picture.copy_to(&bytes)?;
        let bytes = self.units.filed(&bytes.to_vec())?;
        #[expect(
            clippy::cast_possible_truncation,
            reason = "it is the time that the film said"
        )]
        let at_us = at_us as i64;
        let length = u32::try_from(bytes.len()).map_err(|_| "a picture is too large")?;
        self.writer
            .add_picture(at_us, length, picture.kind() == "key");
        self.add(&bytes);
        Ok(())
    }
}

/// How a browser says colours are written. Those with more light than usual do not stay what
/// they are.
fn colours(space: &JsValue) -> Result<Colours, Left> {
    let said = |name: &str| {
        let said = Reflect::get(space, &name.into()).ok()?;
        said.as_string()
    };
    let (matrix, primaries) = (said("matrix"), said("primaries"));
    let transfer = said("transfer");
    let number = |name: Option<&str>| match name {
        Some("bt709" | "gbr") => Some(1),
        Some("bt470bg") => Some(5),
        Some("smpte170m") => Some(6),
        Some("iec61966-2-1") => Some(13),
        Some("bt2020" | "bt2020-ncl" | "pq" | "hlg" | "smpte432" | "linear") => None,
        // Nobody said it.
        _ => Some(2),
    };
    let known = number(primaries.as_deref())
        .zip(number(transfer.as_deref()))
        .zip(number(matrix.as_deref()));
    let ((primaries, transfer), matrix) = known.ok_or("its colours would not stay")?;
    let is_full = Reflect::get(space, &"fullRange".into());
    Ok(Colours::Written(Written {
        primaries,
        transfer,
        matrix,
        is_full: is_full.is_ok_and(|is_full| is_full.is_truthy()),
    }))
}

/// A decoder and an encoder, one after the other.
struct Work {
    decoder: Decoder,
    encoder: Rc<Encoder>,
    state: Rc<RefCell<State>>,
    changed: Rc<Notify>,
    // They are called by the two above, which are closed before.
    _ends: [Closure<dyn FnMut(JsValue, JsValue)>; 3],
}

impl Drop for Work {
    fn drop(&mut self) {
        // One that failed is closed already.
        let _ = self.decoder.close();
        let _ = self.encoder.close();
    }
}

impl Work {
    fn open(film: &Film, plan: Plan, from: &Object, to: &Object) -> Result<Self, Left> {
        let state = Rc::new(RefCell::new(State {
            writer: Writer::new(film.turned.clone(), film.sound.as_ref()),
            units: Units::default(),
            colours: None,
            inside: 0,
            key_us: None,
            last_us: None,
            sounds: 0,
            parts: Array::new(),
            next: Vec::new(),
            problem: None,
        }));
        let changed = Rc::new(Notify::new());
        let own = (Rc::clone(&state), Rc::clone(&changed));
        let came_out =
            Closure::<dyn FnMut(JsValue, JsValue)>::new(move |picture: JsValue, about| {
                let picture = picture.unchecked_into();
                let mut state = own.0.borrow_mut();
                if let Err(problem) = state.encoded(&picture, &about) {
                    state.problem.get_or_insert(problem);
                }
                own.1.notify_one();
            });
        let own = (Rc::clone(&state), Rc::clone(&changed));
        let failed = Closure::<dyn FnMut(JsValue, JsValue)>::new(move |problem: JsValue, _| {
            own.0.borrow_mut().problem.get_or_insert(problem.into());
            own.1.notify_one();
        });
        let encoder = Encoder::new(&ends(&came_out, &failed)?)?;
        encoder.configure(to)?;
        let encoder = Rc::new(encoder);

        let own = (Rc::clone(&state), Rc::clone(&changed), Rc::clone(&encoder));
        let seen = Closure::<dyn FnMut(JsValue, JsValue)>::new(move |frame: JsValue, _| {
            let frame: Frame = frame.unchecked_into();
            let how = own.0.borrow_mut().decoded(&frame);
            let given = how.and_then(|how| match how {
                Some(how) => Ok(own.2.encode(&frame, &how)?),
                None => Ok(()),
            });
            frame.close();
            if let Err(problem) = given {
                own.0.borrow_mut().problem.get_or_insert(problem);
            }
            own.1.notify_one();
        });
        let decoder = Decoder::new(&ends(&seen, &failed)?)?;
        decoder.configure(from)?;
        tracing::debug!(?plan, "a film gets lighter");
        Ok(Self {
            decoder,
            encoder,
            state,
            changed,
            _ends: [came_out, failed, seen],
        })
    }

    fn length(&self) -> u64 {
        self.state.borrow().writer.length()
    }

    /// Whether nothing failed.
    fn check(&self) -> Result<(), Left> {
        self.state.borrow_mut().problem.take().map_or(Ok(()), Err)
    }

    /// Waits until there is room for one more picture.
    async fn has_room(&self) -> Result<(), Left> {
        loop {
            self.check()?;
            if self.state.borrow().inside < MOST_INSIDE {
                return Ok(());
            }
            tokio::select! {
                () = self.changed.notified() => {}
                () = sleep(PATIENCE) => return Err("nothing happens any more".into()),
            }
        }
    }

    fn decode(&self, at_us: i64, piece: &Piece, bytes: &[u8]) -> Result<(), Left> {
        let kind = if piece.is_key { "key" } else { "delta" };
        let picture = Encoded::new(&object(&[
            ("type", kind.into()),
            ("timestamp", number(at_us).into()),
            ("data", Uint8Array::from(bytes).into()),
        ])?)?;
        self.decoder.decode(&picture)?;
        self.state.borrow_mut().inside += 1;
        Ok(())
    }

    /// Adds what is heard until the last picture that came out, or all of the rest once they all
    /// did.
    async fn keep_sound(&self, film: &Film, source: &mut Window<'_>) -> Result<(), Left> {
        let Some(track) = &film.sound else {
            return Ok(());
        };
        while let Some(piece) = self.due(track) {
            let bytes = source.read(&piece).await?;
            let mut state = self.state.borrow_mut();
            state.writer.add_sound(&piece);
            state.add(bytes);
            state.sounds += 1;
        }
        Ok(())
    }

    fn due(&self, track: &Track) -> Option<Piece> {
        let state = self.state.borrow();
        let piece = track.pieces.get(state.sounds)?;
        let is_end = state.inside == 0 && state.last_us.is_some();
        let until_us = state.last_us.unwrap_or(0.0);
        (is_end || number(track.at_us(piece)) <= until_us).then_some(*piece)
    }

    /// Waits for the last pictures.
    async fn end(&self) -> Result<(), Left> {
        done(self.decoder.flush()?).await?;
        self.check()?;
        done(self.encoder.flush()?).await?;
        self.check()?;
        self.state.borrow_mut().inside = 0;
        Ok(())
    }

    fn finish(&self, plan: Plan, name: &str) -> Result<File, Left> {
        let mut state = self.state.borrow_mut();
        state.pass_on();
        let colours = state.colours.unwrap_or(Colours::Said);
        let codec: Codec = state.units.codec(plan.size, colours)?;
        let head = state.writer.head(&codec)?;
        state.parts.unshift(&Uint8Array::from(&head[..]));
        let about = FilePropertyBag::new();
        about.set_type(KIND);
        let name = renamed(name, "mp4");
        let file = File::new_with_u8_array_sequence_and_options(&state.parts, &name, &about)?;
        Ok(file)
    }
}

type End = Closure<dyn FnMut(JsValue, JsValue)>;

/// Where a codec puts what it made, and says that it failed.
fn ends(output: &End, error: &End) -> Result<Object, JsValue> {
    let of = |end: &End| end.as_ref().unchecked_ref::<Function>().into();
    object(&[("output", of(output)), ("error", of(error))])
}
