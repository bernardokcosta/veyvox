//! Captures a screen or a window of X11.
//!
//! X11 does not give pictures by itself: the server says that something changed, and then the
//! whole picture is asked for.

use std::sync::Arc;

use x11rb::{
    connection::Connection as _,
    protocol::{
        Event,
        damage::{ConnectionExt as _, Damage, ReportLevel},
        randr::{ConnectionExt as _, NotifyMask},
        xproto::{
            ChangeWindowAttributesAux, ConnectionExt as _, Drawable, EventMask, Pixmap, Window,
        },
    },
};

use super::{
    Result,
    cursor::Cursor,
    display::{Area, Display},
    failed,
    grab::Grabber,
    sources::{Place, area_of, screens},
    unreachable,
};
use crate::{
    Picture, Plan, Problem, Size,
    live::{self, Live},
    pixels::Order,
    screen::See,
    worker::Work,
};

/// Captures until it is told to stop or what it captures is gone.
pub(in crate::system::linux) fn capture(
    source: &str,
    plan: Plan,
    work: &Work,
    opened: &mut dyn FnMut(),
    see: See,
) -> std::result::Result<(), Problem> {
    let place = Place::of(source).ok_or(Problem::Missing)?;
    let display = Display::open().map_err(|error| unreachable(&error))?;
    let mut capture = match place {
        Place::Screen(name) => Capture::of_screen(display, name),
        Place::Window(window) => Capture::of_window(display, window),
    }?;
    live::run(&mut capture, plan, work, opened, see)
}

/// What is captured.
enum Target {
    Screen {
        name: String,
    },
    Window {
        window: Window,
        /// The one it is in on the desktop, with its title and edges.
        top: Window,
        /// All of it, if the server has that.
        whole: Option<Pixmap>,
    },
}

struct Capture {
    display: Display,
    target: Target,
    area: Area,
    order: Order,
    grabber: Grabber,
    damage: Option<Damage>,
    /// Something is not as in the last picture.
    is_changed: bool,
    /// It is not there any more.
    is_gone: bool,
    cursor: Option<Cursor>,
    size: Size,
}

impl Capture {
    fn of_screen(display: Display, name: String) -> std::result::Result<Self, Problem> {
        let area = find(&display, &name)?;
        if display.can.monitors {
            let events = NotifyMask::SCREEN_CHANGE | NotifyMask::OUTPUT_CHANGE;
            let asked = display
                .connection
                .randr_select_input(display.root(), events);
            asked.map_err(|error| failed(&error.into()))?.ignore_error();
        }
        let (watched, visual) = (display.root(), display.root_visual());
        Self::new(display, Target::Screen { name }, area, watched, visual)
    }

    fn of_window(display: Display, window: Window) -> std::result::Result<Self, Problem> {
        let events = ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY);
        let connection = &display.connection;
        let found = (|| {
            connection
                .change_window_attributes(window, &events)?
                .check()?;
            let visual = connection.get_window_attributes(window)?.reply()?.visual;
            let whole = if display.can.composite {
                Some(display.whole(window)?)
            } else {
                None
            };
            let top = top_of(&display, window)?;
            Ok((visual, area_of(&display, window)?, top, whole))
        })();
        let (visual, area, top, whole) = found.map_err(|error: super::ReplyOrIdError| {
            tracing::debug!(%error, "a window cannot be captured");
            Problem::Missing
        })?;
        let target = Target::Window { window, top, whole };
        Self::new(display, target, area, window, visual)
    }

    fn new(
        display: Display,
        target: Target,
        area: Area,
        watched: Window,
        visual: u32,
    ) -> std::result::Result<Self, Problem> {
        let order = display.order(visual).ok_or_else(|| {
            tracing::warn!("the colours of the X server are of an unknown kind");
            Problem::Failed
        })?;
        let mut capture = Self {
            display,
            target,
            area,
            order,
            grabber: Grabber::default(),
            damage: None,
            is_changed: true,
            is_gone: false,
            cursor: None,
            size: Size::default(),
        };
        if capture.display.can.damage {
            capture.damage = capture
                .watch(watched)
                .inspect_err(|error| tracing::debug!(%error, "changes are not told"))
                .ok();
        }
        Ok(capture)
    }

    fn watch(&self, window: Window) -> Result<Damage> {
        let connection = &self.display.connection;
        let damage = connection.generate_id()?;
        connection
            .damage_create(damage, window, ReportLevel::NON_EMPTY)?
            .check()?;
        Ok(damage)
    }

    /// Reads all that the server said since the last time.
    fn hear(&mut self) -> Result<()> {
        let (mut is_other, mut is_moved) = (false, false);
        while let Some(event) = self.display.connection.poll_for_event()? {
            match event {
                Event::DamageNotify(_) => self.is_changed = true,
                Event::RandrScreenChangeNotify(_)
                | Event::RandrNotify(_)
                | Event::ReparentNotify(_) => is_moved = true,
                Event::ConfigureNotify(event) => {
                    is_other |= (event.width, event.height) != (self.area.width, self.area.height);
                }
                Event::MapNotify(_) => is_other = true,
                Event::DestroyNotify(_) => self.is_gone = true,
                _ => {}
            }
        }
        if let Some(damage) = self.damage.filter(|_| self.is_changed) {
            // From here on it tells again, so that nothing after the next picture is missed.
            let done = self
                .display
                .connection
                .damage_subtract(damage, 0_u32, 0_u32);
            done?.ignore_error();
        }
        if is_moved {
            self.find_again()?;
        }
        if is_other {
            self.measure()?;
        }
        Ok(())
    }

    /// The screens are others, or a window is in another one.
    fn find_again(&mut self) -> Result<()> {
        self.is_changed = true;
        match &mut self.target {
            Target::Screen { name } => match find(&self.display, name) {
                Ok(area) => self.area = area,
                Err(_) => self.is_gone = true,
            },
            Target::Window { window, top, .. } => *top = top_of(&self.display, *window)?,
        }
        Ok(())
    }

    /// A window has another size, or is there again.
    fn measure(&mut self) -> Result<()> {
        self.is_changed = true;
        if let Target::Window { window, whole, .. } = &mut self.target {
            self.area = area_of(&self.display, *window)?;
            if let Some(old) = whole {
                // It stays the picture of the old size for as long as somebody has it.
                let new = self.display.whole_again(*window)?;
                self.display.connection.free_pixmap(*old)?.ignore_error();
                *old = new;
            }
        }
        Ok(())
    }

    fn picture(&mut self, size: Size) -> Result<Option<Arc<dyn Picture>>> {
        self.hear()?;
        let cursor = match &self.target {
            Target::Screen { .. } => Cursor::on_screen(&self.display, self.area)?,
            Target::Window { window, top, .. } => {
                Cursor::on_window(&self.display, *window, *top, self.area)?
            }
        };
        let is_same = self.damage.is_some() && !self.is_changed && cursor == self.cursor;
        if self.is_gone || (is_same && size == self.size) {
            return Ok(None);
        }

        let (from, area) = self.place();
        let grabbed = self.grabber.grab(&self.display, from, area)?;
        if let Some(cursor) = &cursor {
            cursor.draw(grabbed.bytes, area, self.order);
        }
        let picture = grabbed.pixels(self.order).picture(size);
        self.is_changed = false;
        (self.cursor, self.size) = (cursor, size);
        Ok(Some(picture))
    }

    /// What to take, and which part of it.
    fn place(&self) -> (Drawable, Area) {
        match self.target {
            Target::Screen { .. } => (self.display.root(), self.area),
            Target::Window {
                whole: Some(whole), ..
            } => (whole, self.area),
            Target::Window { window, .. } => (
                window,
                Area {
                    x: 0,
                    y: 0,
                    ..self.area
                },
            ),
        }
    }
}

impl Live for Capture {
    const IS_ASKED: bool = true;

    fn take(&mut self, plan: Plan) -> std::result::Result<Option<Arc<dyn Picture>>, Problem> {
        match self.picture(plan.size_of(self.area.size())) {
            Ok(picture) => Ok(picture),
            // A window can be of another size or gone since it was looked at.
            Err(super::ReplyOrIdError::X11Error(error)) => {
                tracing::trace!(?error, "no picture this time");
                Ok(None)
            }
            Err(error) => Err(failed(&error)),
        }
    }

    fn is_gone(&mut self) -> bool {
        self.is_gone
    }
}

/// Where a screen is.
fn find(display: &Display, name: &str) -> std::result::Result<Area, Problem> {
    let screens = screens(display).map_err(|error| failed(&error))?;
    let found = screens.into_iter().find(|one| one.name == name);
    found.map(|one| one.area).ok_or(Problem::Missing)
}

/// The window on the desktop that another one is in, or itself.
fn top_of(display: &Display, window: Window) -> Result<Window> {
    let mut top = window;
    loop {
        let tree = display.connection.query_tree(top)?.reply()?;
        if tree.parent == tree.root || tree.parent == x11rb::NONE {
            return Ok(top);
        }
        top = tree.parent;
    }
}
