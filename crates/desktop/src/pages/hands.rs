//! What the window has to do with the mouse and the keyboard for pages of others.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{Arc, Weak},
};

use dioxus_native::winit::{
    dpi::{PhysicalPosition, Position},
    event::{DeviceEvent, ElementState, WindowEvent},
    window::{CursorGrabMode, Window},
};
use veyvox_pages::engine::{Input, PageId, PageOrder, Spot};
use veyvox_ui::Hold;

/// How far the mouse goes from its place in the middle of the window before it is put back
/// there. Less than half of the smallest window, and more than one step of a fast hand.
const LEASH: f64 = 100.0;

/// Between the window and whoever has a page open. Everything happens on the thread of the
/// window.
pub(crate) struct Hands {
    window: RefCell<Option<Weak<dyn Window>>>,
    held: RefCell<Option<Held>>,
    written: RefCell<Option<String>>,
    tell: Box<dyn Fn(PageOrder)>,
    /// Whether every step of the mouse was told to come as it is, without a place.
    is_raw: Cell<bool>,
}

/// The mouse while a page has it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Held {
    page: PageId,
    /// Where it was, and is again afterwards.
    home: Spot,
    /// Where it is kept meanwhile.
    middle: Spot,
    /// Where it was seen last.
    last: Spot,
    /// Whether it was put back, and nothing is heard of that yet.
    is_returning: bool,
}

impl Held {
    /// How far the mouse went, and whether it has to be put back.
    fn go(&mut self, to: Spot) -> (Spot, bool) {
        // What it did before it was put back can still be on its way.
        if self.is_returning && distance(to, self.middle) < distance(to, self.last) {
            self.is_returning = false;
            self.last = self.middle;
        }
        let by = Spot {
            x: to.x - self.last.x,
            y: to.y - self.last.y,
        };
        self.last = to;
        let is_far = !self.is_returning && distance(to, self.middle) > LEASH;
        self.is_returning |= is_far;
        (by, is_far)
    }
}

fn distance(one: Spot, other: Spot) -> f64 {
    (one.x - other.x).hypot(one.y - other.y)
}

fn spot(position: PhysicalPosition<f64>) -> Spot {
    Spot {
        x: position.x,
        y: position.y,
    }
}

fn position(spot: Spot) -> Position {
    PhysicalPosition::new(spot.x, spot.y).into()
}

impl Hands {
    pub(super) fn new(tell: impl Fn(PageOrder) + 'static) -> Rc<Self> {
        Rc::new(Self {
            window: RefCell::default(),
            held: RefCell::default(),
            written: RefCell::default(),
            tell: Box::new(tell),
            is_raw: Cell::default(),
        })
    }

    pub(super) fn set_window(&self, window: &Arc<dyn Window>) {
        *self.window.borrow_mut() = Some(Arc::downgrade(window));
    }

    fn window(&self) -> Option<Arc<dyn Window>> {
        self.window.borrow().as_ref()?.upgrade()
    }

    pub(super) fn written(&self) -> Option<String> {
        self.written.borrow().clone()
    }

    pub(super) fn hold(&self, hold: Option<Hold>) {
        let before = self.held.take();
        let Some(window) = self.window() else {
            return;
        };
        let Some(hold) = hold else {
            if let Some(before) = before {
                self.let_go(&*window, before.home);
            }
            return;
        };
        if let Some(before) = before {
            // The mouse is held already.
            *self.held.borrow_mut() = Some(Held {
                page: hold.page,
                ..before
            });
            return;
        }
        let size = window.surface_size();
        let middle = Spot {
            x: f64::from(size.width / 2),
            y: f64::from(size.height / 2),
        };
        let Some(is_raw) = grab(&*window, middle) else {
            // The page hears that it did not get it.
            (self.tell)(PageOrder::Input(hold.page, Input::Release));
            return;
        };
        window.set_cursor_visible(false);
        self.is_raw.set(is_raw);
        let home = Spot {
            x: hold.x,
            y: hold.y,
        };
        *self.held.borrow_mut() = Some(Held {
            page: hold.page,
            home,
            middle,
            last: home,
            is_returning: true,
        });
    }

    fn let_go(&self, window: &dyn Window, home: Spot) {
        // Not every system puts it anywhere. Then it stays where it is.
        let _ = window.set_cursor_position(position(home));
        if let Err(error) = window.set_cursor_grab(CursorGrabMode::None) {
            tracing::warn!(%error, "the mouse is not let go");
        }
        window.set_cursor_visible(true);
        self.is_raw.set(false);
    }

    /// Hears something before the app does. Returns what is left of it for the app.
    pub(crate) fn hear(&self, event: WindowEvent) -> Option<WindowEvent> {
        match event {
            WindowEvent::KeyboardInput { ref event, .. } => {
                if event.state == ElementState::Pressed {
                    *self.written.borrow_mut() = event.text.as_ref().map(ToString::to_string);
                }
            }
            WindowEvent::Focused(false) => {
                let held = self.held.borrow().map(|held| held.page);
                if let Some(page) = held {
                    self.hold(None);
                    (self.tell)(PageOrder::Input(page, Input::Release));
                }
            }
            WindowEvent::PointerMoved { position, .. } if self.held.borrow().is_some() => {
                self.moved(spot(position));
                return None;
            }
            WindowEvent::PointerEntered { .. } | WindowEvent::PointerLeft { .. }
                if self.held.borrow().is_some() =>
            {
                return None;
            }
            WindowEvent::PointerButton {
                device_id,
                state,
                primary,
                button,
                is_macos_activation_click,
                ..
            } if let Some(held) = *self.held.borrow() => {
                // For the app the mouse is where it was all the time.
                return Some(WindowEvent::PointerButton {
                    device_id,
                    state,
                    position: PhysicalPosition::new(held.home.x, held.home.y),
                    primary,
                    button,
                    is_macos_activation_click,
                });
            }
            _ => {}
        }
        Some(event)
    }

    fn moved(&self, to: Spot) {
        if self.is_raw.get() {
            return;
        }
        let mut held = self.held.borrow_mut();
        let Some(held) = held.as_mut() else {
            return;
        };
        let (by, is_far) = held.go(to);
        self.turn(held.page, by);
        if is_far && let Some(window) = self.window() {
            let _ = window.set_cursor_position(position(held.middle));
        }
    }

    /// Hears a device, on systems where a mouse that is held has no place.
    pub(crate) fn hear_device(&self, event: &DeviceEvent) {
        if let DeviceEvent::PointerMotion { delta: (x, y) } = *event
            && self.is_raw.get()
            && let Some(held) = *self.held.borrow()
        {
            self.turn(held.page, Spot { x, y });
        }
    }

    fn turn(&self, page: PageId, by: Spot) {
        if by != Spot::default() {
            (self.tell)(PageOrder::Input(page, Input::Turn(by)));
        }
    }
}

/// Keeps the mouse in the window. `Some(true)` if only its steps are told from then on, and
/// `None` if the system does not do it.
///
/// Windows would tell the steps too, but only to one part of a program, and that is the one
/// for keys in other windows.
fn grab(window: &dyn Window, middle: Spot) -> Option<bool> {
    let is_kept = window.set_cursor_grab(CursorGrabMode::Confined).is_ok();
    if is_kept && window.set_cursor_position(position(middle)).is_ok() {
        return Some(false);
    }
    let result = window.set_cursor_grab(CursorGrabMode::Locked);
    result
        .inspect_err(|error| tracing::warn!(%error, "the mouse cannot be held"))
        .ok()
        .map(|()| true)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use dioxus_native::winit::event::PointerSource;

    use super::*;

    const PAGE: PageId = PageId(1);
    const MIDDLE: Spot = Spot { x: 400.0, y: 300.0 };

    const fn held() -> Held {
        Held {
            page: PAGE,
            home: Spot { x: 20.0, y: 20.0 },
            middle: MIDDLE,
            last: MIDDLE,
            is_returning: false,
        }
    }

    const fn at(x: f64, y: f64) -> Spot {
        Spot { x, y }
    }

    #[test]
    fn a_mouse_that_is_held_goes_as_far_as_the_hand() {
        let mut held = held();

        assert_eq!(held.go(at(410.0, 295.0)), (at(10.0, -5.0), false));
        assert_eq!(held.go(at(405.0, 295.0)), (at(-5.0, 0.0), false));
    }

    #[test]
    fn putting_the_mouse_back_is_no_movement() {
        let mut held = held();
        assert_eq!(held.go(at(510.0, 300.0)), (at(110.0, 0.0), true));

        // This happened before it was put back, and that once is enough.
        assert_eq!(held.go(at(530.0, 300.0)), (at(20.0, 0.0), false));
        // This is the first after it.
        assert_eq!(held.go(at(403.0, 300.0)), (at(3.0, 0.0), false));
        assert_eq!(held.go(at(404.0, 300.0)), (at(1.0, 0.0), false));
    }

    #[test]
    fn the_app_hears_of_the_mouse_only_what_a_page_does_not_have() {
        let told = Rc::new(RefCell::new(Vec::new()));
        let hands = Hands::new({
            let told = Rc::clone(&told);
            move |order| told.borrow_mut().push(order)
        });
        let moved = WindowEvent::PointerMoved {
            device_id: None,
            position: PhysicalPosition::new(401.0, 300.0),
            primary: true,
            source: PointerSource::Mouse,
        };
        assert!(hands.hear(moved.clone()).is_some());
        assert_eq!(*told.borrow(), []);

        *hands.held.borrow_mut() = Some(held());
        assert!(hands.hear(moved).is_none());
        let turn = PageOrder::Input(PAGE, Input::Turn(at(1.0, 0.0)));
        assert_eq!(*told.borrow(), [turn]);
    }
}
