//! Plays a script against the user interface without a window, and takes pictures of it.
//! Only with the feature `stage`, for tests: nobody's mouse is needed, and the pictures are
//! the same on every computer.
//!
//! ```text
//! veyvox-desktop stage "click 36 86" "wait 500" "type hello" "key shift+enter" "shot a.png"
//! ```

mod detector;

use std::{
    env,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    thread::sleep,
    time::{Duration, Instant},
};

use anyhow::{Context, bail, ensure};
use anyrender::{ImageRenderer, NullScenePainter, RenderContext as _};
use anyrender_skia::SkiaImageRenderer;
use blitz_dom::Document;
use blitz_paint::paint_scene;
use blitz_traits::{
    events::{
        BlitzDataTransfer, BlitzDragEvent, BlitzDragOperation, BlitzKeyEvent, BlitzPointerEvent,
        BlitzPointerId, BlitzWheelDelta, BlitzWheelEvent, BlitzWheelPhase, BlitzWheelSource,
        KeyState, MouseEventButton, MouseEventButtons, Point, PointerCoords, PointerDetails,
        UiEvent,
    },
    shell::{ColorScheme, Viewport},
};
use dioxus::prelude::*;
use dioxus_native::DioxusDocument;
use keyboard_types::{Code, Key, Location, Modifiers, NamedKey};
use tokio::sync::watch;
use veyvox_client::Token;
use veyvox_locale::{Catalog, Language};
use veyvox_native::{
    page::{Page, document},
    resources::Resources,
};
use veyvox_ui::{
    Facts, Host as _, Recovery, Remedy, Rescuer, TitleBar, Trouble, UpdateState, UpdateWay,
};

use crate::{
    computer::{Computer, open_link},
    dialogs::Choices,
    shell::SIZE,
    window::{Programs, app},
};

pub(crate) use detector::detector;

const FRAME: Duration = Duration::from_millis(8);
/// What happens right after a step belongs to it.
const AFTER_STEP: Duration = Duration::from_millis(40);

/// The steps, if this was started to play some.
pub(crate) fn script() -> Option<Vec<String>> {
    let mut words = std::env::args().skip(1);
    (words.next()? == "stage").then(|| words.collect())
}

/// What is chosen when a file or place is asked for: `VEYVOX_STAGE_FILES`, as in `PATH`, and
/// the folder `VEYVOX_STAGE_FOLDER`.
pub(crate) fn choices() -> Choices {
    let files = env::var_os("VEYVOX_STAGE_FILES").unwrap_or_default();
    Choices {
        files: env::split_paths(&files).collect(),
        folder: env::var_os("VEYVOX_STAGE_FOLDER").map_or_else(PathBuf::new, PathBuf::from),
    }
}

/// The screen of a phone, if `VEYVOX_STAGE_PHONE` is there: everything looks as on one.
pub(crate) fn phone() -> Option<(u32, u32)> {
    env::var_os("VEYVOX_STAGE_PHONE").map(|_| (412, 839))
}

/// The bar on top of the window: none on a phone, and otherwise what `VEYVOX_STAGE_BAR` says,
/// `mac` or `none`, and otherwise the one of this computer.
pub(crate) fn title_bar(own: TitleBar) -> Option<TitleBar> {
    let wanted = env::var("VEYVOX_STAGE_BAR").unwrap_or_default();
    match wanted.as_str() {
        _ if phone().is_some() => None,
        "none" => None,
        "mac" => Some(TitleBar::AroundButtons),
        _ => Some(own),
    }
}

/// Who is signed in, if `VEYVOX_STAGE_TOKEN` says it.
pub(crate) fn token() -> Option<Token> {
    let token = env::var("VEYVOX_STAGE_TOKEN").ok()?;
    script().map(|_| Token::new(token))
}

/// Which page is played, if it is not the app: `recovery`.
const PAGE: &str = "VEYVOX_STAGE_PAGE";
/// What is known about a new version, such as `ready 2.0.0`, `loading 2.0.0 40`, `newest` or
/// `failed`, after `by-hand` or `elsewhere` if the app does not install it.
const UPDATE: &str = "VEYVOX_STAGE_UPDATE";

/// Whether the start of the app waits for it.
const UPDATE_WAITS: &str = "VEYVOX_STAGE_UPDATE_WAITS";

/// Whether the start waits for that, as long as the script goes on.
pub(crate) fn waits_for_update() -> bool {
    env::var_os(UPDATE_WAITS).is_some()
}

/// What the script wants to be known about a new version.
pub(crate) fn update() -> anyhow::Result<Option<(UpdateWay, UpdateState)>> {
    let Ok(told) = env::var(UPDATE) else {
        return Ok(None);
    };
    let mut words = told.split_whitespace().peekable();
    let way = match words.peek() {
        Some(&"by-hand") => UpdateWay::ByHand,
        Some(&"elsewhere") => UpdateWay::Elsewhere,
        _ => UpdateWay::Own,
    };
    if way != UpdateWay::Own {
        words.next();
    }
    let state = words.next().unwrap_or("unknown");
    let version = words.next().map(ToOwned::to_owned);
    let state = match (state, version) {
        ("unknown", _) => UpdateState::Unknown,
        ("checking", _) => UpdateState::Checking,
        ("newest", _) => UpdateState::Newest,
        ("failed", version) => UpdateState::Failed { version },
        ("available", Some(version)) => UpdateState::Available { version },
        ("ready", Some(version)) => UpdateState::Ready { version },
        ("loading", Some(version)) => UpdateState::Loading {
            version,
            percent: words.next().unwrap_or("0").parse()?,
            bytes_per_second: 3 * 1024 * 1024,
        },
        _ => bail!("no such state of a new version"),
    };
    Ok(Some((way, state)))
}

/// The page that helps, for an app that failed.
#[component]
fn Help() -> Element {
    use_context_provider(|| Rc::new(Pretended(consume_context())) as Rc<dyn Rescuer>);
    rsx! {
        Recovery {}
    }
}

struct Pretended(Rc<Computer>);

impl Rescuer for Pretended {
    fn facts(&self) -> Facts {
        Facts {
            trouble: Trouble::Crashed,
            detail: "windows x86_64 main ui/src/app.rs:1".to_owned(),
            version: self.0.version(),
            way: self.0.update_way(),
        }
    }

    fn catalog(&self) -> Catalog {
        Catalog::load(Language::best_of(self.0.languages()))
    }

    fn updates(&self) -> watch::Receiver<UpdateState> {
        self.0.updates()
    }

    fn update_trouble(&self) -> Option<String> {
        self.0.update_trouble()
    }

    /// Only a program that runs can be helped.
    fn help(&self, _remedy: Remedy) {}
}

/// Plays the steps one after the other.
pub(crate) fn play(
    computer: Computer,
    programs: &Programs,
    resources: Resources,
    script: &[String],
) -> anyhow::Result<()> {
    let computer = Rc::new(computer);
    let page = if env::var(PAGE).is_ok_and(|page| page == "recovery") {
        Help
    } else {
        Page
    };
    let page = app(page, &computer, programs);
    let mut stage = Stage::new(document(page, resources, open_link));
    for step in script {
        stage
            .step(step)
            .with_context(|| format!("cannot do \"{step}\""))?;
        stage.run(AFTER_STEP);
    }
    computer.files.finish();
    Ok(())
}

struct Stage {
    document: DioxusDocument,
    /// One for all pictures: it keeps what widgets gave it.
    painter: SkiaImageRenderer,
    started: Instant,
    size: (u32, u32),
    mouse: (f32, f32),
    buttons: MouseEventButtons,
    /// What is on the page: the mouse, or a finger.
    pointer: BlitzPointerId,
}

impl Stage {
    fn new(mut document: DioxusDocument) -> Self {
        document.initial_build();
        let mut stage = Self {
            document,
            painter: SkiaImageRenderer::new(0, 0),
            started: Instant::now(),
            size: (0, 0),
            mouse: (0.0, 0.0),
            buttons: MouseEventButtons::None,
            pointer: BlitzPointerId::mouse(),
        };
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the size of a window"
        )]
        let (width, height) = phone().unwrap_or((SIZE.width as u32, SIZE.height as u32));
        stage.resize(width, height);
        stage
    }

    fn resize(&mut self, width: u32, height: u32) {
        self.size = (width, height);
        self.painter.resize(width, height);
        let mut document = self.document.inner_mut();
        let mut viewport = Viewport::new(width, height, 1.0, ColorScheme::Dark);
        viewport.set_zoom(document.viewport().zoom());
        document.set_viewport(viewport);
    }

    /// Lets time pass, as a window would.
    fn run(&mut self, time: Duration) {
        let end = Instant::now() + time;
        loop {
            while self.document.poll(None) {}
            let now = self.started.elapsed().as_secs_f64();
            self.document.resolve_and_settle(now, None);
            if Instant::now() >= end {
                break;
            }
            sleep(FRAME);
        }
    }

    /// Holds a file over the window, and lets go of it if it `is_dropped`.
    fn drag(&mut self, place: &str, file: &Path, is_dropped: bool) -> anyhow::Result<()> {
        self.move_to(place)?;
        let mut data = BlitzDataTransfer::new();
        data.add_file(file.to_owned());
        data.set_drop_effect(BlitzDragOperation::Copy);
        let event = BlitzDragEvent::new(self.coords(), data);
        self.document
            .handle_ui_event(UiEvent::DragOver(event.clone()));
        if is_dropped {
            self.document.handle_ui_event(UiEvent::Drop(event));
        }
        Ok(())
    }

    fn step(&mut self, step: &str) -> anyhow::Result<()> {
        let (verb, rest) = step.split_once(' ').unwrap_or((step, ""));
        match verb {
            "move" => self.move_to(rest)?,
            "click" => self.click(rest, MouseEventButton::Main)?,
            "tap" => {
                self.pointer = BlitzPointerId::finger(0);
                self.mouse = numbers(rest)?.into();
                self.press(MouseEventButton::Main);
                self.release(MouseEventButton::Main);
                self.pointer = BlitzPointerId::mouse();
            }
            "right" => self.click(rest, MouseEventButton::Secondary)?,
            "press" => {
                self.move_to(rest)?;
                self.press(MouseEventButton::Main);
            }
            "release" => self.release(MouseEventButton::Main),
            "wheel" => {
                let (place, lines) = rest.rsplit_once(' ').context("needs x, y and lines")?;
                self.move_to(place)?;
                self.wheel(lines.parse()?);
            }
            "type" => {
                for letter in rest.chars() {
                    self.key(&Key::Character(letter.to_string()), Modifiers::empty());
                }
            }
            "key" => {
                let (key, modifiers) = read_key(rest)?;
                self.key(&key, modifiers);
            }
            "drag" | "drop" => {
                let (place, file) = rest.rsplit_once(' ').context("needs x, y and a file")?;
                self.drag(place, Path::new(file), verb == "drop")?;
            }
            "wait" => self.run(Duration::from_millis(rest.parse()?)),
            "size" => {
                let [width, height] = numbers(rest)?;
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "the size of a window"
                )]
                self.resize(width as u32, height as u32);
            }
            "shot" => self.shot(rest)?,
            "cost" => self.cost(rest.parse()?),
            "heard" => self.heard(),
            _ => bail!("no such step"),
        }
        Ok(())
    }

    /// Prints what a screen reader finds.
    fn heard(&self) {
        let start = Instant::now();
        let tree = self.document.inner().build_accessibility_tree();
        println!("{} parts in {:?}", tree.nodes.len(), start.elapsed());
        let nodes: std::collections::HashMap<_, _> = tree.nodes.into_iter().collect();
        let mut waiting = vec![(tree.tree.map(|tree| tree.root), 0)];
        while let Some((Some(id), depth)) = waiting.pop() {
            let Some(node) = nodes.get(&id) else {
                continue;
            };
            let bounds = node.bounds().unwrap_or_default();
            println!(
                "{:depth$}{:?} {:?} {:?} ({:.0} {:.0} {:.0} {:.0}){}",
                "",
                node.role(),
                node.label().unwrap_or_default(),
                node.value().unwrap_or_default(),
                bounds.x0,
                bounds.y0,
                bounds.width(),
                bounds.height(),
                if tree.focus == id { " focus" } else { "" },
            );
            let children = node.children().iter().rev();
            waiting.extend(children.map(|child| (Some(*child), depth + 2)));
        }
    }

    /// Where the mouse is on the page. The steps say it in pixels of the pictures.
    fn coords(&self) -> PointerCoords {
        let zoom = self.document.inner().viewport().zoom();
        let (x, y) = (self.mouse.0 / zoom, self.mouse.1 / zoom);
        PointerCoords {
            page_x: x,
            page_y: y,
            screen_x: x,
            screen_y: y,
            client_x: x,
            client_y: y,
        }
    }

    fn pointer(&self, button: MouseEventButton) -> BlitzPointerEvent {
        BlitzPointerEvent {
            id: self.pointer,
            is_primary: true,
            coords: self.coords(),
            button,
            buttons: self.buttons,
            mods: Modifiers::empty(),
            details: PointerDetails::default(),
            element: Point::default(),
            active_pointers: Arc::default(),
        }
    }

    fn tell(&mut self, event: UiEvent) {
        self.document.handle_ui_event(event);
        self.run(Duration::ZERO);
    }

    fn move_to(&mut self, place: &str) -> anyhow::Result<()> {
        let [x, y] = numbers(place)?;
        self.mouse = (x, y);
        let event = self.pointer(MouseEventButton::Main);
        self.tell(UiEvent::PointerMove(event));
        Ok(())
    }

    fn click(&mut self, place: &str, button: MouseEventButton) -> anyhow::Result<()> {
        self.move_to(place)?;
        self.press(button);
        self.release(button);
        Ok(())
    }

    fn press(&mut self, button: MouseEventButton) {
        self.buttons = button.into();
        let event = self.pointer(button);
        self.tell(UiEvent::PointerDown(event));
    }

    fn release(&mut self, button: MouseEventButton) {
        self.buttons = MouseEventButtons::None;
        let event = self.pointer(button);
        self.tell(UiEvent::PointerUp(event));
    }

    fn wheel(&mut self, lines: f64) {
        let event = BlitzWheelEvent {
            delta: BlitzWheelDelta::Lines(0.0, lines),
            phase: BlitzWheelPhase::Moved,
            source: BlitzWheelSource::Wheel,
            coords: self.coords(),
            buttons: self.buttons,
            mods: Modifiers::empty(),
            element: Point::default(),
        };
        self.tell(UiEvent::Wheel(event));
    }

    fn key(&mut self, key: &Key, modifiers: Modifiers) {
        let held: Vec<(Modifiers, NamedKey, Code)> = MODIFIERS
            .into_iter()
            .filter(|(modifier, ..)| modifiers.contains(*modifier))
            .collect();
        for (modifier, key, code) in &held {
            self.press_key(&Key::Named(*key), *code, *modifier);
        }
        self.press_key(key, code(key), modifiers);
        self.release_key(key, code(key), modifiers);
        for (_, key, code) in held.iter().rev() {
            self.release_key(&Key::Named(*key), *code, Modifiers::empty());
        }
    }

    fn press_key(&mut self, key: &Key, code: Code, modifiers: Modifiers) {
        let text = match key {
            Key::Character(text) => Some(text.as_str().into()),
            Key::Named(_) => None,
        };
        let event = BlitzKeyEvent {
            text,
            ..key_event(key, code, modifiers, KeyState::Pressed)
        };
        self.tell(UiEvent::KeyDown(event));
    }

    fn release_key(&mut self, key: &Key, code: Code, modifiers: Modifiers) {
        let event = key_event(key, code, modifiers, KeyState::Released);
        self.tell(UiEvent::KeyUp(event));
    }

    /// Says what so many frames cost: to find out what is where, to say what is to be drawn,
    /// and to draw it. The processor does the last here, and the graphics card in a window.
    fn cost(&mut self, frames: u32) {
        let (mut thinking, mut telling) = (Duration::ZERO, Duration::ZERO);
        let mut drawing = Duration::ZERO;
        let mut moving = 0;
        let mut pixels = Vec::new();
        for _ in 0..frames {
            sleep(FRAME);
            let begin = Instant::now();
            while self.document.poll(None) {}
            let now = self.started.elapsed().as_secs_f64();
            self.document.resolve_and_settle(now, None);
            moving += u32::from(self.document.inner().is_animating());
            thinking += begin.elapsed();

            let (width, height) = self.size;
            let mut document = self.document.inner_mut();
            let scale = document.viewport().scale_f64();
            let begin = Instant::now();
            let mut nobody = NullScenePainter::new();
            paint_scene(&mut nobody, &mut document, scale, width, height, 0, 0);
            telling += begin.elapsed();

            let begin = Instant::now();
            self.painter.render_to_vec(
                |scene| paint_scene(scene, &mut document, scale, width, height, 0, 0),
                &mut pixels,
            );
            drawing += begin.elapsed();
        }
        let each = |all: Duration| all.as_secs_f64() * 1_000.0 / f64::from(frames.max(1));
        tracing::info!(
            thinking_ms = each(thinking),
            telling_ms = each(telling),
            drawing_ms = each(drawing),
            moving,
            "what {frames} frames cost"
        );
    }

    fn shot(&mut self, path: &str) -> anyhow::Result<()> {
        let (width, height) = self.size;
        let mut pixels = Vec::new();
        let mut document = self.document.inner_mut();
        let scale = document.viewport().scale_f64();
        let gone = document.take_pending_resource_deallocations();
        self.painter.render_to_vec(
            |scene| {
                for picture in gone {
                    scene.unregister_resource(picture);
                }
                paint_scene(scene, &mut document, scale, width, height, 0, 0);
            },
            &mut pixels,
        );
        let picture = image::RgbaImage::from_raw(width, height, pixels);
        picture
            .context("the picture has another size")?
            .save(path)?;
        Ok(())
    }
}

/// The keys that are held for others, as a keyboard sends them.
const MODIFIERS: [(Modifiers, NamedKey, Code); 4] = [
    (Modifiers::CONTROL, NamedKey::Control, Code::ControlLeft),
    (Modifiers::SHIFT, NamedKey::Shift, Code::ShiftLeft),
    (Modifiers::ALT, NamedKey::Alt, Code::AltLeft),
    (Modifiers::META, NamedKey::Meta, Code::MetaLeft),
];

fn key_event(key: &Key, code: Code, modifiers: Modifiers, state: KeyState) -> BlitzKeyEvent {
    BlitzKeyEvent {
        key: key.clone(),
        code,
        modifiers,
        location: Location::Standard,
        is_auto_repeating: false,
        is_composing: false,
        state,
        text: None,
    }
}

/// Where a key is on an American keyboard.
fn code(key: &Key) -> Code {
    let name = match key {
        Key::Character(letter) if letter.chars().all(|it| it.is_ascii_digit()) => {
            format!("Digit{letter}")
        }
        Key::Character(letter) => format!("Key{}", letter.to_uppercase()),
        Key::Named(key) => key.to_string(),
    };
    name.parse().unwrap_or(Code::Unidentified)
}

/// A key with what is held down, such as `ctrl+shift+Enter`.
fn read_key(text: &str) -> anyhow::Result<(Key, Modifiers)> {
    let mut modifiers = Modifiers::empty();
    let mut parts = text.split('+').peekable();
    let mut key = "";
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            key = part;
            break;
        }
        modifiers |= match part {
            "ctrl" => Modifiers::CONTROL,
            "shift" => Modifiers::SHIFT,
            "alt" => Modifiers::ALT,
            "meta" => Modifiers::META,
            _ => bail!("no such modifier"),
        };
    }
    ensure!(!key.is_empty(), "no key");
    let named = key.parse::<NamedKey>().map(Key::Named);
    Ok((
        named.unwrap_or_else(|_| Key::Character(key.to_owned())),
        modifiers,
    ))
}

fn numbers<const N: usize>(text: &str) -> anyhow::Result<[f32; N]> {
    let numbers: Vec<f32> = text
        .split_whitespace()
        .map(str::parse)
        .collect::<Result<_, _>>()?;
    numbers
        .try_into()
        .ok()
        .with_context(|| format!("needs {N} numbers"))
}
