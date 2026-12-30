//! Lists that hold still while their content changes, such as the messages of a chat.
//!
//! What a browser does by itself, `overflow-anchor`, does not follow the end and is not in
//! every one. This corrects the offset after every change and before it is drawn: observers
//! are told in between.

use std::{any::Any, cell::RefCell, rc::Rc};

use wasm_bindgen::{JsCast as _, JsValue, closure::Closure};
use web_sys::{
    Element, Event, HtmlElement, MutationObserver, MutationObserverInit, ScrollBehavior,
    ScrollToOptions,
    js_sys::{Array, Function, Reflect},
};

use super::Listener;
use crate::anchor::{Here, Layout, Row};

const ANCHOR: &str = "data-scroll-anchor";
const ROW: &str = "data-scroll-row";
const HERE: &str = "data-scroll-here";

/// Says when something has another size, which `web-sys` does not know yet.
struct Sizes(JsValue);

impl Sizes {
    fn new(told: &Function) -> Result<Self, JsValue> {
        let window = web_sys::window().ok_or(JsValue::NULL)?;
        let kind: Function = Reflect::get(&window, &"ResizeObserver".into())?.dyn_into()?;
        Reflect::construct(&kind, &Array::of1(told)).map(Self)
    }

    fn call(&self, name: &str, about: &Array) -> Result<(), JsValue> {
        let method: Function = Reflect::get(&self.0, &name.into())?.dyn_into()?;
        method.apply(&self.0, about).map(drop)
    }

    fn observe(&self, element: &Element) -> Result<(), JsValue> {
        self.call("observe", &Array::of1(element))
    }
}

impl Drop for Sizes {
    fn drop(&mut self) {
        let _ = self.call("disconnect", &Array::new());
    }
}

/// Looks after a list for as long as it exists.
struct Held {
    changes: MutationObserver,
    _sizes: Sizes,
    _told: Closure<dyn FnMut()>,
    _scrolled: Listener<Event>,
}

impl Drop for Held {
    fn drop(&mut self) {
        self.changes.disconnect();
    }
}

struct List {
    element: HtmlElement,
    before: RefCell<Option<Before>>,
}

struct Before {
    layout: Layout<Element>,
    offset: f64,
    /// The last request to scroll to a row that was followed.
    token: Option<String>,
}

/// Looks after a list for as long as what this gives is kept.
pub(super) fn hold(element: &Element) -> Result<Rc<dyn Any>, JsValue> {
    let element: HtmlElement = element.clone().dyn_into()?;
    element.style().set_property("overflow-anchor", "none")?;
    let list = Rc::new(List {
        element: element.clone(),
        before: RefCell::default(),
    });

    let changed = Rc::clone(&list);
    let told = Closure::<dyn FnMut()>::new(move || {
        if let Err(error) = changed.correct() {
            tracing::warn!(?error, "a list may have moved");
        }
    });
    let observer = MutationObserver::new(told.as_ref().unchecked_ref())?;
    let about = MutationObserverInit::new();
    about.set_child_list(true);
    about.set_subtree(true);
    about.set_attribute_filter(&Array::of2(&HERE.into(), &ANCHOR.into()));
    observer.observe_with_options(&element, &about)?;
    // Pictures and texts get larger without anything being added.
    let sizes = Sizes::new(told.as_ref().unchecked_ref())?;
    sizes.observe(&element)?;
    let parts = element.children();
    for at in 0..parts.length() {
        if let Some(part) = parts.item(at) {
            sizes.observe(&part)?;
        }
    }

    let moved = Rc::clone(&list);
    let scrolled = Listener::new(&element, "scroll", move |_: Event| {
        if let Some(before) = &mut *moved.before.borrow_mut() {
            before.offset = offset(&moved.element);
        }
    })?;
    list.correct()?;
    Ok(Rc::new(Held {
        changes: observer,
        _sizes: sizes,
        _told: told,
        _scrolled: scrolled,
    }))
}

/// `scrollTop` as it is: with its part behind the point, which `web-sys` leaves out.
fn offset(element: &Element) -> f64 {
    let offset = Reflect::get(element, &"scrollTop".into());
    offset.ok().and_then(|it| it.as_f64()).unwrap_or_default()
}

impl List {
    /// Shows what was there before the content changed.
    fn correct(&self) -> Result<(), JsValue> {
        let (now, here) = self.measure()?;
        let there = offset(&self.element);
        let mut before = self.before.borrow_mut();
        let old_token = before.as_ref().and_then(|it| it.token.clone());
        let here = here.filter(|here| Some(&here.token) != old_token.as_ref());
        let asked = here.as_ref().and_then(|here| now.offset_of(here));
        let follows_end = self.element.get_attribute(ANCHOR).as_deref() == Some("end");
        let wanted = asked.unwrap_or_else(|| match &*before {
            None => now.end,
            Some(before) => {
                // With less content the browser may have cut the offset short already.
                let was_cut = before.offset > now.end && there >= now.end - 1.0;
                let offset = if was_cut { before.offset } else { there };
                now.hold(&before.layout, offset, follows_end)
            }
        });
        let is_news = before
            .as_ref()
            .is_none_or(|it| now.is_news_after(&it.layout));
        let token = here.filter(|_| asked.is_some()).map(|here| here.token);
        *before = Some(Before {
            layout: now,
            offset: wanted,
            token: token.or(old_token),
        });
        // What follows can lead here again.
        drop(before);

        if (wanted - there).abs() >= 0.5 {
            let to = ScrollToOptions::new();
            to.set_top(wanted);
            to.set_behavior(ScrollBehavior::Instant);
            self.element.scroll_with_scroll_to_options(&to);
        } else if is_news {
            self.element.dispatch_event(&Event::new("scroll")?)?;
        }
        Ok(())
    }

    fn measure(&self) -> Result<(Layout<Element>, Option<Here<Element>>), JsValue> {
        let element = &self.element;
        let around = element.get_bounding_client_rect();
        // Places are counted in the pixels of the window, and sizes in those of the page.
        let ratio = match element.offset_height() {
            0 => 1.0,
            height => around.height() / f64::from(height),
        };
        let start = around.top() - offset(element) * ratio;
        let found = element.query_selector_all(&format!("[{ROW}]"))?;
        let mut rows = Vec::with_capacity(found.length() as usize);
        let mut here = None;
        for at in 0..found.length() {
            let Some(row) = found.get(at) else {
                continue;
            };
            let row: Element = row.unchecked_into();
            let place = row.get_bounding_client_rect();
            if let Some(value) = row.get_attribute(HERE) {
                here = Here::read(row.clone(), &value).or(here);
            }
            rows.push(Row {
                id: row,
                top: (place.top() - start) / ratio,
                height: place.height() / ratio,
            });
        }
        let height = f64::from(element.scroll_height());
        let client_height = f64::from(element.client_height());
        let layout = Layout {
            rows,
            end: (height - client_height).max(0.0),
            height,
            client_height,
        };
        Ok((layout, here))
    }
}
