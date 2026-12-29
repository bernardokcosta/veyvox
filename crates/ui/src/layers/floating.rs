use std::rc::Rc;

use dioxus::{
    html::geometry::{PixelsRect, PixelsSize},
    prelude::*,
};

use super::{
    Above, Align, Kind, Side,
    placement::{Corner, beside, inside},
    use_layers,
};
use crate::measure;

/// An element on the page, to put something next to it.
#[derive(Clone)]
pub(crate) struct Handle(pub(crate) Rc<MountedData>);

impl PartialEq for Handle {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// What something floats next to.
#[derive(Clone, PartialEq)]
pub(crate) enum At {
    Element(Handle),
    /// Where something was that may be gone by now.
    Place(PixelsRect),
    /// With its corner here, as a menu under the mouse.
    Point(Corner),
}

/// Something small next to what it belongs to. Goes away with a click on anything else.
#[component]
pub(crate) fn Floating(
    at: ReadSignal<At>,
    #[props(default = Side::Below)] side: Side,
    #[props(default)] align: Align,
    #[props(default = 8.0)] gap: f64,
    #[props(default)] class: String,
    ondismiss: Callback<()>,
    children: Element,
) -> Element {
    let layers = use_layers();
    let mut size = use_signal(|| None::<PixelsSize>);
    let mut corner = use_signal(|| None::<Corner>);
    use_effect(move || {
        let Some(size) = size() else {
            return;
        };
        let window = (layers.size)();
        match at() {
            At::Point(point) => corner.set(Some(inside(point, size, window))),
            At::Place(around) => {
                corner.set(Some(beside(&around, size, window, side, align, gap)));
            }
            At::Element(Handle(element)) => {
                spawn(async move {
                    // Fails only if it is gone, and then so is this, soon.
                    if let Ok(around) = measure::around(&element).await {
                        corner.set(Some(beside(&around, size, window, side, align, gap)));
                    }
                });
            }
        }
    });
    let opener = match &*at.read() {
        At::Element(element) => Some(element.clone()),
        _ => None,
    };
    let place = match corner() {
        Some(corner) => format!("left:{}px;top:{}px", corner.x, corner.y),
        // Its size has to be known first.
        None => "left:0;top:0;visibility:hidden".to_owned(),
    };
    rsx! {
        Above { kind: Kind::Popover, ondismiss, opener,
            div {
                class: "fixed z-[200] {class}",
                style: place,
                onresize: move |event| {
                    if let Ok(new) = event.get_border_box_size()
                        && *size.peek() != Some(new)
                    {
                        size.set(Some(new));
                    }
                },
                {children}
            }
        }
    }
}
