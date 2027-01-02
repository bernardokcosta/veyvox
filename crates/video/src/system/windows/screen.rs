//! Captures screens and windows, as Windows offers it to programs that record.
//!
//! The pictures are made on the graphics card and stay there: each is brought to its size and
//! to the format of encoders in one step.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use windows::{
    Foundation::TypedEventHandler,
    Graphics::{
        Capture::{
            Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureAccess,
            GraphicsCaptureAccessKind, GraphicsCaptureItem, GraphicsCaptureSession,
        },
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Graphics::{
            Direct3D11::{D3D11_TEXTURE2D_DESC, ID3D11Texture2D},
            Dxgi::IDXGIDevice,
        },
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
        },
        UI::WindowsAndMessaging::IsWindow,
    },
    core::{Interface as _, Result, factory},
};

use super::{
    card::{Card, hurry},
    colour,
    convert::Converter,
    sources::{self, Place},
    surface::{CardPicture, Colours, Pool, Surface},
    tone::ToneMapper,
};
use crate::{
    Part, Picture, Plan, Problem, ScreenSetup, Size,
    capture::Cadence,
    screen::See,
    worker::{Wake, Work},
};

/// How many pictures Windows makes before the first has to be given back: one that waits until
/// it is due, one that comes, and one that is made.
const FRAMES: i32 = 3;
/// How many pictures can be on their way: the encoder keeps up to seven, and others go to the
/// window that shows what is shared. Without a free one a new picture is lost.
const PICTURES: usize = 12;
/// How long to wait for the first picture.
const PATIENCE: Duration = Duration::from_secs(10);
/// How often to look whether a window is still there. Some go without Windows telling.
const LOOK: Duration = Duration::from_millis(500);

/// Captures until it is told to stop or what it captures is gone.
pub(crate) fn capture_screen(
    setup: &ScreenSetup,
    work: &Arc<Work>,
    opened: &mut dyn FnMut(),
    see: See,
) -> std::result::Result<(), Problem> {
    let place = setup
        .source
        .as_deref()
        .and_then(sources::find)
        .ok_or(Problem::Missing)?;
    let mut capture = Capture::open(place, setup, work, see).map_err(|error| failed(&error))?;
    capture.work(work, opened)
}

fn failed(error: &windows::core::Error) -> Problem {
    tracing::warn!(%error, "a screen cannot be captured");
    Problem::Failed
}

struct Capture {
    card: Arc<Card>,
    device: IDirect3DDevice,
    place: Place,
    format: DirectXPixelFormat,
    frames: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    /// How large what is captured is.
    whole: SizeInt32,
    plan: Plan,
    cadence: Cadence,
    /// The newest picture, if it came before the next one is due. It may be the last for a
    /// long time.
    early: Option<Direct3D11CaptureFrame>,
    pool: Option<Pool>,
    converter: Option<Converter>,
    /// Brings bright colours into the usual range, if that is wanted.
    tone: Option<ToneMapper>,
    last: Option<Arc<CardPicture>>,
    see: See,
}

impl Capture {
    fn open(place: Place, setup: &ScreenSetup, work: &Arc<Work>, see: See) -> Result<Self> {
        let card = Card::get()?;
        // SAFETY: the devices are counted by whoever keeps them, and a handle that is not one
        // any more only gives an error.
        let (device, item) = unsafe {
            let device = CreateDirect3D11DeviceFromDXGIDevice(&card.device.cast::<IDXGIDevice>()?)?
                .cast::<IDirect3DDevice>()?;
            let items = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            let item: GraphicsCaptureItem = match place {
                Place::Screen(screen) => items.CreateForMonitor(screen)?,
                Place::Window(window) => items.CreateForWindow(window)?,
            };
            (device, item)
        };

        let format = if setup.is_sdr {
            DirectXPixelFormat::R16G16B16A16Float
        } else {
            DirectXPixelFormat::B8G8R8A8UIntNormalized
        };
        let whole = item.Size()?;
        let frames =
            Direct3D11CaptureFramePool::CreateFreeThreaded(&device, format, FRAMES, whole)?;
        let session = frames.CreateCaptureSession(&item)?;
        without_border(&session);

        let of_frames = Arc::clone(work);
        frames.FrameArrived(&TypedEventHandler::new(move |_, _| {
            of_frames.has_picture();
            Ok(())
        }))?;
        let of_item = Arc::clone(work);
        item.Closed(&TypedEventHandler::new(move |_, _| {
            of_item.has_closed();
            Ok(())
        }))?;

        let tone = setup.is_sdr.then(|| ToneMapper::new(&card)).transpose()?;
        at_least_this_often(&session, setup.plan);
        session.StartCapture()?;
        Ok(Self {
            card,
            device,
            place,
            format,
            frames,
            session,
            whole,
            plan: setup.plan,
            cadence: Cadence::new(setup.plan),
            early: None,
            pool: None,
            converter: None,
            tone,
            last: None,
            see,
        })
    }

    fn work(&mut self, work: &Work, opened: &mut dyn FnMut()) -> std::result::Result<(), Problem> {
        hurry();
        let start = Instant::now();
        loop {
            let look = Instant::now() + LOOK;
            let due = self.early.as_ref().and_then(|_| self.cadence.due());
            let until = [due, self.cadence.again()].into_iter().flatten();
            let done = match work.wait(until.fold(look, Instant::min)) {
                Wake::Stop => return Ok(()),
                Wake::Closed => return Err(Problem::Missing),
                Wake::Picture => self.take(),
                Wake::Plan(plan) => {
                    self.plan = plan;
                    self.cadence.set(plan);
                    at_least_this_often(&self.session, plan);
                    Ok(())
                }
                Wake::Time => Ok(()),
            };
            if let Err(error) = done.and_then(|()| self.pass_on_due()) {
                return Err(failed(&error));
            }

            self.repeat();
            if self.last.is_some() {
                opened();
            } else if start.elapsed() > PATIENCE {
                tracing::warn!("a screen gives no picture");
                return Err(Problem::Failed);
            }
            if self.place.is_gone() {
                return Err(Problem::Missing);
            }
        }
    }

    /// Takes the newest picture there is.
    fn take(&mut self) -> Result<()> {
        // An error means that there is none.
        while let Ok(newer) = self.frames.TryGetNextFrame() {
            if let Some(older) = self.early.replace(newer) {
                older.Close()?;
            }
        }
        Ok(())
    }

    /// Passes the newest picture on, if it is time for one.
    fn pass_on_due(&mut self) -> Result<()> {
        let now = Instant::now();
        if !self.cadence.is_due(now) {
            return Ok(());
        }
        let Some(frame) = self.early.take() else {
            return Ok(());
        };
        self.pass_on(&frame, now)?;

        let whole = frame.ContentSize()?;
        frame.Close()?;
        if whole != self.whole && whole.Width > 0 && whole.Height > 0 {
            // The next pictures are of the new size.
            self.whole = whole;
            self.frames
                .Recreate(&self.device, self.format, FRAMES, whole)?;
        }
        Ok(())
    }

    fn pass_on(&mut self, frame: &Direct3D11CaptureFrame, now: Instant) -> Result<()> {
        let mut about = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: the surface of a frame is such a texture, and the place lives until the call
        // returns.
        let texture: ID3D11Texture2D = unsafe {
            let surface: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
            let texture: ID3D11Texture2D = surface.GetInterface()?;
            texture.GetDesc(&raw mut about);
            texture
        };
        let content = frame.ContentSize()?;
        let side = |value: i32| value.max(0).cast_unsigned();
        let whole = Size::new(side(about.Width.cast_signed()), about.Height);
        // While a window changes its size, they do not agree for a moment.
        let shown = Size::new(
            side(content.Width).min(whole.width),
            side(content.Height).min(whole.height),
        );
        if shown.is_empty() {
            return Ok(());
        }

        let mut surface = Surface {
            texture,
            slice: 0,
            colours: Colours::Screen,
            size: whole,
        };
        if let Some(tone) = &mut self.tone {
            let range = colour::range(self.place)?;
            surface = tone.map(&self.card, &surface, shown, range)?;
        }
        if let Some(picture) = self.converted(&surface, shown)? {
            let picture = Arc::new(picture);
            self.last = Some(Arc::clone(&picture));
            self.cadence.changed(now);
            (self.see)(picture, now);
        }
        Ok(())
    }

    /// In the size that is wanted. `None` if all that came before are still in use.
    fn converted(&mut self, surface: &Surface, shown: Size) -> Result<Option<CardPicture>> {
        let size = self.plan.size_of(shown);
        let pool = match self.pool.take().filter(|pool| pool.size() == size) {
            Some(pool) => pool,
            None => Pool::new(Arc::clone(&self.card), size, PICTURES),
        };
        let taken = pool.take()?;
        self.pool = Some(pool);
        let Some(taken) = taken else {
            return Ok(None);
        };

        let fitting = self.converter.take();
        let converter = match fitting.filter(|one| one.is_for(surface.size, size)) {
            Some(converter) => converter,
            None => Converter::new(&self.card, surface.size, size)?,
        };
        let target = converter.target(&self.card, taken.texture(), Colours::Bt709)?;
        converter.convert(&self.card, surface, Part::all(shown), &target)?;
        self.converter = Some(converter);
        Ok(Some(taken.into_picture(Arc::clone(&self.card), size)))
    }

    fn repeat(&mut self) {
        let now = Instant::now();
        if self.cadence.again().is_some_and(|again| again <= now)
            && let Some(last) = &self.last
        {
            self.cadence.repeated(now);
            (self.see)(Arc::clone(last) as Arc<dyn Picture>, now);
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        // What fails here is gone anyway.
        let _ = self.session.Close();
        let _ = self.frames.Close();
    }
}

/// Asks Windows for pictures often enough. By itself it gives 60 in a second at most, which is
/// too few for a faster share, and leaves no choice for a steady one of 60. Twice as many as
/// are wanted are enough for both, and each more costs a copy of the screen.
fn at_least_this_often(session: &GraphicsCaptureSession, plan: Plan) {
    // Older versions do not know it, and give every picture of the screen.
    if let Err(error) = session.SetMinUpdateInterval((plan.pause() / 2).into()) {
        tracing::debug!(%error, "Windows decides how often there is a picture");
    }
}

/// Asks Windows not to draw a border around what is captured. The app says itself that it is
/// shared. Older versions always draw it.
fn without_border(session: &GraphicsCaptureSession) {
    let done = GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless)
        .and_then(|asked| asked.join())
        .and_then(|_| session.SetIsBorderRequired(false));
    if let Err(error) = done {
        tracing::debug!(%error, "there is a border around what is captured");
    }
}

impl Place {
    fn is_gone(self) -> bool {
        match self {
            // The capture says so itself.
            Self::Screen(_) => false,
            // SAFETY: it takes a number, which may be of a window that is gone.
            Self::Window(window) => !unsafe { IsWindow(Some(window)) }.as_bool(),
        }
    }
}
