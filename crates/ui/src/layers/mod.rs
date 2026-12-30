//! What appears above everything else: menus, pickers and dialogs.
//!
//! Whoever shows one keeps it in their own `rsx!`, inside of [`Above`]. It is drawn at the
//! end of the page, where nothing cuts it off. Contexts from around it do not reach it:
//! what it needs is a property.

mod dialog;
mod drag;
mod floating;
mod held;
mod menu;
mod placement;
mod pull;
mod sheet;
mod sorting;
mod text_menu;

use std::rc::Rc;

use dioxus::{html::geometry::PixelsSize, prelude::*};

use crate::tasks::Keeper;

pub(crate) use dialog::{Confirm, Danger, Dialog, OnPhone, Width};
pub(crate) use drag::Dragging;
pub(crate) use floating::{At, Floating, Handle};
pub(crate) use held::{Held, use_held};
pub(crate) use menu::{Item, Menu, MenuLayer, Menus, action, use_menu};
pub(crate) use placement::{Align, Corner, Side};
pub(crate) use sheet::{Room, Sheet};
pub(crate) use sorting::{Over, Sorted, Sorting, use_edges, use_row, use_sorting};
pub(crate) use text_menu::use_text_menu;

/// How a layer goes away, besides by what is in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// With Escape. It covers everything below, and has the focus.
    Dialog,
    /// Also with a click on anything else.
    Popover,
    /// By itself, when the mouse is let go.
    Drag,
    /// Lies in the page itself, over a part of it. Escape closes it.
    Drawer,
}

#[derive(Clone)]
struct Layer {
    id: u64,
    kind: Kind,
    content: Element,
    ondismiss: Callback<()>,
    /// What it belongs to: another press on that does not close it.
    opener: Option<Handle>,
    element: Option<Rc<MountedData>>,
}

/// Everything that is above the page, the lowest first.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Layers {
    shown: Signal<Vec<Layer>>,
    next: Signal<u64>,
    /// How large the page is.
    size: Signal<PixelsSize>,
    /// Who has the focus when nothing is above the page.
    home: Signal<Option<Rc<MountedData>>>,
    page: Signal<Option<Rc<MountedData>>>,
    /// Gives it to somebody else the next time.
    instead: Signal<Option<Rc<dyn Fn()>>>,
    keeper: Keeper,
}

impl PartialEq for Layer {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Layers {
    pub(crate) fn new() -> Self {
        Self {
            shown: Signal::new(Vec::new()),
            next: Signal::new(0),
            size: Signal::new(PixelsSize::new(1280.0, 800.0)),
            home: Signal::new(None),
            page: Signal::new(None),
            instead: Signal::new(None),
            keeper: Keeper::here(),
        }
    }

    pub(crate) fn set_size(mut self, size: PixelsSize) {
        if *self.size.peek() != size {
            self.size.set(size);
        }
    }

    /// How large the page is.
    pub(crate) fn size(self) -> PixelsSize {
        (self.size)()
    }

    pub(crate) fn set_page(mut self, page: Rc<MountedData>) {
        self.page.set(Some(page));
        self.give_focus_back();
    }

    pub(crate) fn page(self) -> Option<Rc<MountedData>> {
        self.page.peek().clone()
    }

    /// Says who gets the focus back when the last layer goes.
    pub(crate) fn set_home(mut self, home: Option<Rc<MountedData>>) {
        self.home.set(home);
    }

    /// Says who gets the focus back when the menu that is open now goes.
    pub(crate) fn give_instead(mut self, give: Rc<dyn Fn()>) {
        self.instead.set(Some(give));
    }

    fn id(mut self) -> u64 {
        let id = *self.next.peek();
        self.next.set(id + 1);
        id
    }

    fn put(mut self, new: Layer) {
        let mut shown = self.shown.write();
        match shown.iter_mut().find(|layer| layer.id == new.id) {
            Some(layer) => {
                let element = layer.element.take();
                *layer = Layer { element, ..new };
            }
            None => shown.push(new),
        }
    }

    fn remove(mut self, id: u64) {
        self.shown.write().retain(|layer| layer.id != id);
        self.give_focus_back();
    }

    /// Forgets all of them, because whatever they belong to is about to go.
    pub(crate) fn clear(mut self) {
        if !self.shown.peek().is_empty() {
            self.shown.write().clear();
        }
    }

    /// Escape was pressed, and nothing below the page's layers wanted it.
    pub(crate) fn escape(self) -> bool {
        let top = self.shown.peek().last().map(|layer| layer.ondismiss);
        match top {
            Some(ondismiss) => {
                ondismiss.call(());
                true
            }
            None => false,
        }
    }

    /// How many are open.
    pub(crate) fn count(self) -> usize {
        self.shown.read().len()
    }

    /// Whether something is open that has to be closed before the page can be used.
    pub(crate) fn is_covered(self) -> bool {
        let mut layers = self.shown.peek().clone().into_iter();
        layers.any(|layer| layer.kind == Kind::Dialog)
    }

    /// The same for whoever draws, who hears when that changes.
    pub(crate) fn has_dialog(self) -> bool {
        self.shown.read().iter().any(|it| it.kind == Kind::Dialog)
    }

    /// Whether a window, a panel or a menu is open. Whoever asks while drawing hears when that
    /// changes.
    pub(crate) fn has_window(self) -> bool {
        self.shown.read().iter().any(|it| it.kind != Kind::Drag)
    }

    /// The page was pressed.
    pub(crate) fn press_outside(self) {
        self.dismiss_popovers(|_| true);
    }

    /// Something on the page was pressed that opens a popover, or closes it again.
    pub(crate) fn press_opener(self, opener: Option<&Handle>) {
        self.dismiss_popovers(|layer| opener.is_none() || layer.opener.as_ref() != opener);
    }

    fn dismiss_popovers(self, is_left: impl Fn(&Layer) -> bool) {
        let dismissed: Vec<Callback<()>> = self
            .shown
            .peek()
            .iter()
            .filter(|layer| layer.kind == Kind::Popover && is_left(layer))
            .map(|layer| layer.ondismiss)
            .collect();
        for ondismiss in dismissed {
            ondismiss.call(());
        }
    }

    /// Whatever had the focus is gone. Keys go to the window on top again, or to the page.
    pub(crate) fn give_focus_back(mut self) {
        if let Some(give) = self.instead.take() {
            self.keeper.spawn(async move { give() });
            return;
        }
        let dialog = self
            .shown
            .peek()
            .iter()
            .rev()
            .find(|layer| layer.kind == Kind::Dialog)
            .map(|layer| layer.element.clone());
        let next = match dialog {
            Some(dialog) => dialog,
            None => self
                .home
                .peek()
                .clone()
                .or_else(|| self.page.peek().clone()),
        };
        if let Some(next) = next {
            self.keeper.spawn(async move {
                // Fails only if it is gone already.
                let _ = next.set_focus(true).await;
            });
        }
    }
}

pub(crate) fn use_layers() -> Layers {
    use_context()
}

/// Shows its content above everything for as long as it is there itself.
#[component]
pub(crate) fn Above(
    kind: Kind,
    ondismiss: Callback<()>,
    #[props(!optional, default)] opener: Option<Handle>,
    children: Element,
) -> Element {
    let layers = use_layers();
    let id = use_hook(|| layers.id());
    layers.put(Layer {
        id,
        kind,
        content: children,
        ondismiss,
        opener,
        element: None,
    });
    use_drop(move || layers.remove(id));
    rsx! {}
}

/// Where the layers are drawn. Once, after the page.
#[component]
pub(crate) fn LayerStack() -> Element {
    let layers = use_layers();
    let mut shown = layers.shown;
    rsx! {
        for Layer { id , kind , content , .. } in shown.read().clone() {
            div {
                key: "{id}",
                class: "text-txt-primary outline-none",
                tabindex: "-1",
                onmounted: move |event| {
                    let element = event.data();
                    if let Some(layer) = shown.write().iter_mut().find(|layer| layer.id == id) {
                        layer.element = Some(Rc::clone(&element));
                    }
                    async move {
                        if kind == Kind::Dialog {
                            // Fails only if it is gone already.
                            let _ = element.set_focus(true).await;
                        }
                    }
                },
                onmousedown: move |event| {
                    event.stop_propagation();
                    layers.dismiss_popovers(|layer| layer.id > id);
                },
                {content}
            }
        }
    }
}

/// Puts the focus into a field as soon as it is there.
pub(crate) fn focus(event: &MountedEvent) -> impl Future<Output = ()> + use<> {
    let element = event.data();
    async move {
        veyvox_client::time::sleep(crate::host::FRAME).await;
        // Fails only if it is gone already.
        let _ = element.set_focus(true).await;
    }
}
