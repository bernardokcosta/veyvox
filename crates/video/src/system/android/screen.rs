//! The screen of the phone, or one app on it.

use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use ndk::media::image_reader::ImageFormat;
use veyvox_java::{Opening, Question, ScreenOpened, Told, bridge};

use super::{
    problem,
    reader::{Opened, Reader, failed},
};
use crate::{
    Picture, Plan, Problem, ScreenSetup, Size,
    live::{Live, run},
    pixels::{Order, Pixels},
    screen::See,
    worker::Work,
};

/// How large the screen is, which changes when somebody turns the phone.
struct Whole(AtomicU64);

impl Whole {
    fn set(&self, width: u32, height: u32) {
        let both = u64::from(width) << 32 | u64::from(height);
        self.0.store(both, Ordering::Relaxed);
    }

    fn get(&self) -> Size {
        let both = self.0.load(Ordering::Relaxed);
        let low = |value: u64| u32::try_from(value & u64::from(u32::MAX)).unwrap_or_default();
        Size::new(low(both >> 32), low(both))
    }
}

/// Asks the person, then captures until it is told to stop or somebody ends it outside.
pub(crate) fn capture_screen(
    setup: &ScreenSetup,
    work: &Arc<Work>,
    opened: &mut dyn FnMut(),
    see: See,
) -> Result<(), Problem> {
    let screen = Opened::next();
    let _lost = screen.follow(work);
    let whole = Arc::new(Whole(AtomicU64::new(0)));
    let _turning = bridge::listen({
        let (own, whole, work) = (screen.0, Arc::clone(&whole), Arc::clone(work));
        move |told| {
            if let Told::ScreenResized {
                ticket,
                width,
                height,
            } = told
                && *ticket == own
            {
                whole.set(*width, *height);
                work.has_picture();
            }
        }
    });
    let answer = bridge::ask::<Opening<ScreenOpened>>(&Question::OpenScreen { ticket: screen.0 });
    let longest = match answer.ok_or(Problem::Failed)? {
        Opening::Open(about) => {
            whole.set(about.width, about.height);
            about.longest
        }
        Opening::Refused(refusal) => return Err(problem(refusal)),
    };

    let mut live = Screen {
        reader: None,
        size: Size::default(),
        whole,
        longest,
        opened: screen,
        work: Arc::clone(work),
    };
    run(&mut live, setup.plan, work, opened, see)
}

/// Phones are held upright, so what was meant for wide screens holds for the longer side,
/// whichever that is. No side is longer than `longest`.
fn either_way(plan: Plan, longest: u32) -> Plan {
    let side = plan
        .most
        .map_or(longest, |most| most.width.max(most.height).min(longest));
    Plan {
        most: Some(Size::new(side, side)),
        ..plan
    }
}

struct Screen {
    /// `None` until the first picture is wanted.
    reader: Option<Reader>,
    /// How large what it reads is.
    size: Size,
    whole: Arc<Whole>,
    longest: u32,
    opened: Opened,
    work: Arc<Work>,
}

impl Live for Screen {
    const IS_ASKED: bool = false;

    /// Android makes the picture as large as it is wanted, on the graphics card.
    fn take(&mut self, plan: Plan) -> Result<Option<Arc<dyn Picture>>, Problem> {
        let wanted = either_way(plan, self.longest).size_of(self.whole.get());
        let reader = match &self.reader {
            Some(reader) if self.size == wanted => reader,
            _ => {
                let reader = Reader::new(wanted, ImageFormat::RGBA_8888, &self.work)?;
                let drawn = Question::DrawScreen {
                    ticket: self.opened.0,
                    width: wanted.width,
                    height: wanted.height,
                };
                if bridge::ask_onto::<bool>(&drawn, &reader.canvas()?) != Some(true) {
                    return Err(Problem::Failed);
                }
                self.size = wanted;
                // Nobody draws on the one before any more.
                self.reader.insert(reader)
            }
        };
        let Some(image) = reader.newest()? else {
            return Ok(None);
        };
        let stride = image.plane_row_stride(0).map_err(failed)?;
        let pixels = Pixels {
            bytes: image.plane_data(0).map_err(failed)?,
            stride: usize::try_from(stride).unwrap_or(0),
            size: self.size,
            order: Order::Rgbx,
        };
        Ok(Some(pixels.picture(self.size)))
    }
}
