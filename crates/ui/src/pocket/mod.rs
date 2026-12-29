//! How everything looks on a phone: one screen at a time, one above the other.
//!
//! What is on the screens is the same as in the columns of [`Frame`](crate::frame::Frame),
//! and most of it is drawn by the same components. Only how they are put together is here.

mod bar;
mod call;
mod header;
pub(crate) mod shapes;
mod stack;
mod tabs;
mod talk;
mod trail;

mod bookmarks;
mod conversations;
mod folder;
mod friends;
mod game;
mod group;
mod instance;
mod join;
mod members;
mod room;
mod row;
mod settings;
mod spaces;
mod you;

use dioxus::prelude::*;
use veyvox_domain::ids::SpaceId;

use self::{bar::CallBar, stack::Stack, tabs::RootTabs, trail::Trail};
pub(crate) use self::{
    game::GameControls,
    header::Header,
    trail::{Root, Step},
};
use crate::{
    account::Known,
    calls::{use_call, use_look},
    host::use_host,
    layers::use_layers,
    layout::{Layout, use_layout},
    measure,
    parts::use_toasts,
    place::{Place, use_place},
    windows::{Window, use_windows},
};

/// A finger that goes back begins at most so far from the edge.
const EDGE: f64 = 20.0;
/// And moves at least so far.
const SWIPE: f64 = 50.0;

// How high in pixels what lies at the lower edge is: the tabs, the bar of the call, and the
// controls on the screen of the call.
const TABS: u16 = 56;
const BAR: u16 = 64;
const CONTROLS: u16 = 72;

/// Goes from one screen to the next. Without a phone nobody sees them.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Pocket {
    trail: Signal<Trail>,
    layout: Layout,
}

impl Pocket {
    /// Whether the screens are what is seen.
    pub(crate) fn is_used(self) -> bool {
        self.layout.is_pocket()
    }

    pub(crate) fn open(mut self, step: Step) {
        self.trail.write().push(step);
    }

    /// Closes the screen on top. Whether there was one.
    pub(crate) fn back(mut self) -> bool {
        let is_deep = !self.trail.peek().stops().is_empty();
        is_deep && self.trail.write().back()
    }

    /// Closes a screen wherever it is.
    fn close(mut self, step: Step) {
        let is_open = self.trail.peek().stops().iter().any(|it| it.step == step);
        if is_open {
            self.trail.write().close(step);
        }
    }

    pub(crate) fn show(mut self, root: Root) {
        self.trail.write().show(root);
    }

    pub(crate) fn show_space(mut self, space: SpaceId) {
        self.trail.write().show_space(Some(space));
    }

    fn depth(self) -> usize {
        self.trail.read().stops().len()
    }
}

pub(crate) fn use_pocket() -> Pocket {
    use_context()
}

/// The screens, and where somebody is, which are the same thing said in two ways: whichever
/// changed is right.
pub(crate) fn use_pocket_provider() -> Pocket {
    let layout = use_layout();
    let mut trail = use_signal(Trail::default);
    let pocket = use_context_provider(|| Pocket { trail, layout });
    let known: Known = use_context();
    let mut place = use_place();
    let windows = use_windows();
    let mut seen = use_hook(|| CopyValue::new(None::<Place>));

    let tidied = use_memo(move || {
        let known = known.read();
        let now = trail.read();
        let tidied = now.tidied(known.as_ref()?);
        (tidied != *now).then_some(tidied)
    });
    use_effect(move || {
        if let Some(tidied) = tidied() {
            trail.set(tidied);
        }
    });
    use_effect(move || {
        let (here, there) = (place(), trail.read().place());
        if !layout.is_pocket() {
            seen.set(None);
            return;
        }
        let is_moved = *seen.peek() != Some(here);
        if is_moved && here != there {
            trail.write().went(here);
        }
        let there = trail.peek().place();
        seen.set(Some(there));
        if here != there {
            place.set(there);
        }
    });
    // What is a window elsewhere and a screen here.
    use_effect(move || {
        if !layout.is_pocket() {
            return;
        }
        let steps = match windows.shown() {
            Some(Window::Settings(tab)) => vec![Step::Settings, Step::Setting(tab)],
            Some(Window::GroupSettings(id, _)) => vec![Step::Group(id)],
            Some(Window::Bookmarks) => vec![Step::Bookmarks],
            _ => return,
        };
        windows.close();
        let mut trail = trail.write();
        for step in steps {
            if !trail.stops().iter().any(|stop| stop.step == step) {
                trail.push(step);
            }
        }
    });
    pocket
}

/// Tells the browser how much there is that going back closes.
pub(crate) fn use_depth() {
    let host = use_host();
    let layers = use_layers();
    let pocket = use_pocket();
    let look = use_look();
    let depth = use_memo(move || {
        if !pocket.is_used() {
            return 0;
        }
        pocket.depth() + layers.count() + usize::from((look.is_full)())
    });
    let told = std::rc::Rc::clone(&host);
    use_effect(move || told.set_depth(depth()));
    use_drop(move || host.set_depth(0));
}

/// Everything somebody sees on a phone who is signed in.
#[component]
pub(crate) fn Shell() -> Element {
    let pocket = use_pocket();
    let has_call = use_call(|session| session.room().is_some() || session.ringing().is_some());
    let mut finger = use_signal(|| None::<(f64, f64)>);
    let toasts = use_toasts();
    let shows_call = pocket.trail.read().top() == Some(Step::Call);
    let floor = if shows_call {
        CONTROLS
    } else {
        let tabs = if pocket.depth() == 0 { TABS } else { 0 };
        let bar = if has_call { BAR } else { 0 };
        tabs + bar
    };
    use_effect(use_reactive!(|floor| toasts.stand_on(floor)));
    use_drop(move || toasts.stand_on(0));
    rsx! {
        div {
            class: "flex flex-col bg-surface-base",
            // What has to stay above the keyboard ends where that begins.
            style: "height:calc(100% - var(--keyboard));padding-top:var(--safe-top)",
            ontouchstart: move |event| {
                let begins = event.touches().first().map(measure::finger);
                let begins = begins.filter(|point| point.x <= EDGE).map(|point| (point.x, point.y));
                finger.set(begins);
            },
            ontouchmove: move |event| {
                let Some((x, y)) = *finger.peek() else {
                    return;
                };
                let Some(point) = event.touches().first().map(measure::finger) else {
                    return;
                };
                if (point.y - y).abs() > (point.x - x).abs() {
                    // It scrolls.
                    finger.set(None);
                }
            },
            ontouchend: move |event| {
                let Some((x, _)) = finger.take() else {
                    return;
                };
                let ends = event.touches_changed().first().map(measure::finger);
                if ends.is_some_and(|point| point.x - x > SWIPE) {
                    pocket.back();
                }
            },
            ontouchcancel: move |_| finger.set(None),
            Stack {}
            if has_call && !shows_call {
                CallBar {}
            }
            if pocket.depth() == 0 {
                RootTabs {}
            }
        }
    }
}
