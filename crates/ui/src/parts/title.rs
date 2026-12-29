//! What the `title` of something says, under the mouse once that rests on it. A browser
//! does this by itself.

use std::{rc::Rc, time::Duration};

use dioxus::prelude::*;
use veyvox_client::time::{Instant, sleep};

use crate::{host::Host, layers::Corner, tasks::Keeper};

/// How long the mouse rests first.
const REST: Duration = Duration::from_millis(500);
/// How often it is looked whether it does.
const LOOK: Duration = Duration::from_millis(100);
/// How far it is below the tip of the mouse.
const BELOW: f64 = 20.0;
/// How far from the edges of the window it stays.
const EDGE: f64 = 4.0;

/// Shows titles for the whole page.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Titles {
    shown: Signal<Option<(String, Corner)>>,
    /// Where the mouse is, and since when.
    mouse: CopyValue<(Corner, Option<Instant>)>,
    is_waiting: CopyValue<bool>,
    page: CopyValue<Option<Rc<MountedData>>>,
    host: CopyValue<Rc<dyn Host>>,
    keeper: Keeper,
}

impl Titles {
    pub(crate) fn new(host: Rc<dyn Host>) -> Self {
        Self {
            shown: Signal::new(None),
            mouse: CopyValue::new((Corner::zero(), None)),
            is_waiting: CopyValue::new(false),
            page: CopyValue::new(None),
            host: CopyValue::new(host),
            keeper: Keeper::here(),
        }
    }

    pub(crate) fn set_page(mut self, page: Rc<MountedData>) {
        self.page.set(Some(page));
    }

    /// The mouse is somewhere else.
    pub(crate) fn follow(mut self, corner: Corner) {
        self.mouse.set((corner, Some(Instant::now())));
        let is_another = |(shown, _): &(String, Corner)| self.under_mouse().as_ref() != Some(shown);
        if self.shown.peek().as_ref().is_some_and(is_another) {
            self.shown.set(None);
        }
        if self.shown.peek().is_none() && !*self.is_waiting.read() {
            self.is_waiting.set(true);
            self.keeper.spawn(self.wait());
        }
    }

    /// Something else happened: nobody is waiting for an explanation.
    pub(crate) fn hide(mut self) {
        let (corner, _) = *self.mouse.read();
        self.mouse.set((corner, None));
        if self.shown.peek().is_some() {
            self.shown.set(None);
        }
    }

    async fn wait(mut self) {
        loop {
            sleep(LOOK).await;
            let (corner, since) = *self.mouse.read();
            match since {
                None => break,
                Some(since) if since.elapsed() < REST => {}
                Some(_) => {
                    if let Some(title) = self.under_mouse() {
                        self.shown.set(Some((title, corner)));
                    }
                    break;
                }
            }
        }
        self.is_waiting.set(false);
    }

    fn under_mouse(self) -> Option<String> {
        let page = self.page.read();
        self.host.read().title_under_mouse(page.as_ref()?)
    }
}

/// Where the title appears. Once, at the end of everything.
#[component]
pub(crate) fn TitleLayer() -> Element {
    let titles: Titles = use_context();
    let shown = titles.shown.read();
    let Some((text, corner)) = shown.as_ref() else {
        return rsx! {};
    };
    let (left, top) = (corner.x, corner.y + BELOW);
    rsx! {
        // Another text is measured from scratch.
        for text in [text] {
            Title { key: "{text}", text: text.clone(), left, top }
        }
    }
}

#[component]
fn Title(text: String, left: f64, top: f64) -> Element {
    let layers = crate::layers::use_layers();
    let mut moved = use_signal(|| (0.0, 0.0));
    let (x, y) = moved();
    rsx! {
        div {
            role: "tooltip",
            class: "fixed z-[500] max-w-[320px] px-2 py-1 text-xs text-txt-primary bg-surface-elevated border border-border-hard rounded shadow-elevation-high pointer-events-none whitespace-pre-line [overflow-wrap:anywhere]",
            style: "left:{left - x}px;top:{top - y}px",
            onresize: move |event| {
                let Ok(size) = event.get_border_box_size() else {
                    return;
                };
                let window = layers.size();
                let over = |at: f64, length: f64, end: f64| (at + length + EDGE - end).max(0.0);
                let x = over(left, size.width, window.width);
                // Above the mouse, where there is no room below it.
                let y = if over(top, size.height, window.height) > 0.0 {
                    size.height + BELOW + EDGE
                } else {
                    0.0
                };
                if *moved.peek() != (x, y) {
                    moved.set((x, y));
                }
            },
            {text}
        }
    }
}
