//! Fingers: whether they are what this is used with, what a long press means, and how one
//! drags something.

use std::{cell::Cell, cell::RefCell, rc::Rc, time::Duration};

use veyvox_client::time::{Instant, sleep};
use veyvox_ui::Call;
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{
    Document, Element, Event, EventTarget, MediaQueryList, MouseEvent, MouseEventInit, Navigator,
    TouchEvent, Window,
};

use super::{begin, field, listener::Listener, news::News};

/// As long as this it is a long press. Browsers that say so themselves do it a little earlier.
const LONG: Duration = Duration::from_millis(550);
/// And moves no further than this.
const STILL: i32 = 10;
/// The click that comes after it is none, up to this time.
const AFTER: Duration = Duration::from_millis(500);

/// Whether a finger is the main pointer.
pub(super) struct Finger {
    is_coarse: MediaQueryList,
    navigator: Navigator,
}

impl Finger {
    pub(super) fn of(window: &Window) -> Result<Self, JsValue> {
        let is_coarse = window
            .match_media("(pointer: coarse)")?
            .ok_or(JsValue::NULL)?;
        Ok(Self {
            is_coarse,
            navigator: window.navigator(),
        })
    }

    pub(super) fn is_main(&self) -> bool {
        // A phone with a pen says that this is what it is used with.
        let agent = self.navigator.user_agent().unwrap_or_default();
        self.is_coarse.matches()
            || agent.contains("Android") && self.navigator.max_touch_points() > 0
    }

    pub(super) fn listen(&self, news: &Rc<News>) -> Result<(), JsValue> {
        let news = Rc::clone(news);
        Listener::new(&self.is_coarse, "change", move |_: Event| {
            news.tell(Call::Touch);
        })?
        .forever();
        Ok(())
    }
}

/// A finger that may become a long press.
struct Press {
    turn: u32,
    at: (i32, i32),
    target: EventTarget,
}

#[derive(Default)]
struct Presses {
    now: RefCell<Option<Press>>,
    turn: Cell<u32>,
    /// A long press was just answered.
    answered: Cell<Option<Instant>>,
}

impl Presses {
    fn is_just_answered(&self) -> bool {
        let answered = self.answered.get();
        answered.is_some_and(|at| at.elapsed() < AFTER)
    }
}

/// A long press asks what can be done with something, as the other mouse button does. Phones
/// of one maker do not say so themselves.
pub(super) fn hold(window: &Window, document: &Document) -> Result<(), JsValue> {
    let presses = Rc::<Presses>::default();

    let (this, view) = (Rc::clone(&presses), window.clone());
    Listener::new(document, "touchstart", move |event: TouchEvent| {
        this.now.replace(None);
        let touches = event.touches();
        let (1, Some(touch), Some(target)) = (touches.length(), touches.get(0), event.target())
        else {
            return;
        };
        let element = target.dyn_ref::<Element>();
        if element.is_some_and(field::is_one) {
            // Text is chosen like that.
            return;
        }
        let turn = this.turn.get().wrapping_add(1);
        this.turn.set(turn);
        let at = (touch.client_x(), touch.client_y());
        this.now.replace(Some(Press { turn, at, target }));
        let (this, view) = (Rc::clone(&this), view.clone());
        begin(async move {
            sleep(LONG).await;
            let press = this.now.borrow_mut().take_if(|press| press.turn == turn);
            // The browser may have said it itself meanwhile.
            if let Some(press) = press.filter(|_| !this.is_just_answered()) {
                this.answer(&view, &press);
            }
        });
    })?
    .forever();

    let this = Rc::clone(&presses);
    Listener::new(document, "touchmove", move |event: TouchEvent| {
        let Some(touch) = event.touches().get(0) else {
            return;
        };
        let is_far = |press: &mut Press| {
            let (x, y) = (touch.client_x() - press.at.0, touch.client_y() - press.at.1);
            x.abs().max(y.abs()) > STILL
        };
        this.now.borrow_mut().take_if(is_far);
    })?
    .forever();

    for event in ["touchend", "touchcancel"] {
        let this = Rc::clone(&presses);
        Listener::new(document, event, move |event: TouchEvent| {
            this.now.replace(None);
            if this.is_just_answered() && event.cancelable() {
                // Otherwise it becomes a click on what the menu covers by now.
                event.prevent_default();
            }
        })?
        .forever();
    }

    let this = Rc::clone(&presses);
    Listener::new(document, "contextmenu", move |event: MouseEvent| {
        if event.is_trusted() && this.now.replace(None).is_some() {
            this.answered.set(Some(Instant::now()));
        }
    })?
    .forever();
    Ok(())
}

impl Presses {
    fn answer(&self, view: &Window, press: &Press) {
        // Nobody wanted it if nothing was done about it.
        if !act_as_mouse(view, &press.target, "contextmenu", press.at, 0) {
            self.answered.set(Some(Instant::now()));
        }
    }
}

/// Says that the mouse did something there, with these `buttons` held. Returns `false` if
/// that was answered.
fn act_as_mouse(
    view: &Window,
    target: &EventTarget,
    name: &str,
    (x, y): (i32, i32),
    buttons: u16,
) -> bool {
    let how = MouseEventInit::new();
    how.set_bubbles(true);
    how.set_cancelable(true);
    how.set_view(Some(view));
    how.set_client_x(x);
    how.set_client_y(y);
    how.set_buttons(buttons);
    let event = MouseEvent::new_with_mouse_event_init_dict(name, &how);
    event.is_ok_and(|event| target.dispatch_event(&event).unwrap_or(true))
}

/// What a finger that moves on it drags. The style keeps the page from moving meanwhile.
const DRAGGED: &str = "[data-drag]";
/// What is in it but only pressed.
const PRESSED: &str = "button, a, input";
/// The first button of a mouse, held.
const HELD: u16 = 1;
/// What follows the mouse is there this long after the press at the latest.
const READY: Duration = Duration::from_millis(50);

/// Whether a finger there takes hold of something.
fn is_dragged(element: &Element) -> bool {
    let closest = |what| element.closest(what).ok().flatten();
    let Some(dragged) = closest(DRAGGED) else {
        return false;
    };
    closest(PRESSED).is_none_or(|pressed| pressed.contains(Some(&dragged)))
}

/// Drags with a finger what is dragged with a mouse. A browser only says that there was a
/// mouse once the finger is gone.
pub(super) fn drag(window: &Window, document: &Document) -> Result<(), JsValue> {
    let held = Rc::new(Cell::new(None::<(i32, i32)>));

    let (this, view) = (Rc::clone(&held), window.clone());
    Listener::new(document, "touchstart", move |event: TouchEvent| {
        let touches = event.touches();
        let (1, Some(touch), Some(target)) = (touches.length(), touches.get(0), event.target())
        else {
            return;
        };
        if target.dyn_ref::<Element>().is_some_and(is_dragged) {
            let at = (touch.client_x(), touch.client_y());
            this.set(Some(at));
            act_as_mouse(&view, &target, "mousedown", at, HELD);
        }
    })?
    .forever();

    let (this, view, page) = (Rc::clone(&held), window.clone(), document.clone());
    Listener::new(document, "touchmove", move |event: TouchEvent| {
        let (Some(_), Some(touch)) = (this.get(), event.touches().get(0)) else {
            return;
        };
        let at = (touch.client_x(), touch.client_y());
        this.set(Some(at));
        if let Some(there) = there(&page, at) {
            act_as_mouse(&view, &there, "mousemove", at, HELD);
        }
    })?
    .forever();

    for event in ["touchend", "touchcancel"] {
        let (this, view, page) = (Rc::clone(&held), window.clone(), document.clone());
        Listener::new(document, event, move |event: TouchEvent| {
            let Some(at) = this.take() else {
                return;
            };
            if event.cancelable() {
                // It would be pressed once more.
                event.prevent_default();
            }
            let (view, page) = (view.clone(), page.clone());
            begin(async move {
                sleep(READY).await;
                if let Some(there) = there(&page, at) {
                    act_as_mouse(&view, &there, "mouseup", at, 0);
                }
            });
        })?
        .forever();
    }
    Ok(())
}

fn there(page: &Document, (x, y): (i32, i32)) -> Option<Element> {
    // Places in a page are small numbers.
    #[expect(clippy::cast_precision_loss, reason = "no screen is that wide")]
    page.element_from_point(x as f32, y as f32)
}
