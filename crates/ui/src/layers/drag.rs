use dioxus::{
    html::{geometry::euclid::Point2D, input_data::MouseButton},
    prelude::*,
};

use super::{Above, Kind, placement::Corner};
use crate::measure;

/// Follows the mouse over the whole window for as long as it is there. Shown from the press
/// on, it does not lose the mouse when that leaves what is dragged.
#[component]
pub(crate) fn Dragging(
    /// A class such as `cursor-col-resize`.
    #[props(default)]
    cursor: &'static str,
    onmove: Callback<Corner>,
    /// The button was let go.
    onend: Callback<()>,
    /// Somebody thought better of it. Without this it ends like any other.
    #[props(default)]
    oncancel: Option<Callback<()>>,
) -> Element {
    rsx! {
        Above { kind: Kind::Drag, ondismiss: oncancel.unwrap_or(onend),
            div {
                class: "fixed inset-0 z-[400] {cursor}",
                onmousemove: move |event| {
                    // It was let go outside of the window.
                    if !event.held_buttons().contains(MouseButton::Primary) {
                        return onend.call(());
                    }
                    let point = measure::point(&event);
                    onmove.call(Point2D::new(point.x, point.y));
                },
                onmouseup: move |_| onend.call(()),
            }
        }
    }
}
