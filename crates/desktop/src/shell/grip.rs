//! The mouse at the window itself: its edges make it larger and smaller, and its bar moves it.
//! A window without a frame of the system does not do that by itself.
//!
//! The system has the mouse from the press on that begins it, and often nobody hears that it was
//! let go.

use std::cell::Cell;

use dioxus_native::winit::{
    cursor::{Cursor, CursorIcon},
    dpi::{PhysicalPosition, PhysicalSize},
    event::{ButtonSource, ElementState, MouseButton, PointerKind, WindowEvent},
    window::{ResizeDirection, Window},
};
use veyvox_ui::WindowShape;

/// How far from an edge the mouse takes hold of it, in pixels of a usual screen.
const EDGE: f64 = 5.0;
/// The same along an edge for its corners, which are harder to hit.
const CORNER: f64 = 12.0;

/// What the page hears of an event.
#[derive(Debug, PartialEq)]
pub(super) enum Heard {
    /// All of it.
    Event(WindowEvent),
    /// This happened instead.
    Instead(WindowEvent),
    Nothing,
}

/// What the mouse does with the window. Everything happens on its thread.
#[derive(Default)]
pub(crate) struct Grip {
    mouse: Cell<PhysicalPosition<f64>>,
    /// The edge that is under the mouse.
    edge: Cell<Option<ResizeDirection>>,
    /// How many buttons are pressed on the page.
    pressed: Cell<u8>,
    /// Whether the system took the mouse with the press that the page hears now.
    is_taken: Cell<bool>,
    /// Whether the page knows already that the button is not pressed any more.
    knows_release: Cell<bool>,
}

impl Grip {
    /// Where the mouse is.
    pub(crate) fn mouse(&self) -> PhysicalPosition<f64> {
        self.mouse.get()
    }

    /// The system has the mouse from now on.
    pub(crate) fn take(&self) {
        self.is_taken.set(true);
    }

    /// Hears everything before the page does. `has_edges` says that nobody else looks after the
    /// edges of the window.
    pub(super) fn hear(
        &self,
        event: WindowEvent,
        window: &dyn Window,
        shape: WindowShape,
        has_edges: bool,
    ) -> Heard {
        match &event {
            WindowEvent::PointerMoved {
                device_id,
                position,
                primary,
                ..
            } => {
                self.mouse.set(*position);
                if !has_edges {
                    return Heard::Event(event);
                }
                let is_free = shape == WindowShape::Free && self.pressed.get() == 0;
                let edge = is_free
                    .then(|| edge(*position, window.surface_size(), window.scale_factor()))
                    .flatten();
                let before = self.edge.replace(edge);
                if edge != before {
                    let cursor = edge.map_or(CursorIcon::Default, CursorIcon::from);
                    window.set_cursor(Cursor::Icon(cursor));
                }
                match (before, edge) {
                    (_, None) => Heard::Event(event),
                    (None, Some(_)) => Heard::Instead(WindowEvent::PointerLeft {
                        device_id: *device_id,
                        position: Some(*position),
                        primary: *primary,
                        kind: PointerKind::Mouse,
                    }),
                    (Some(_), Some(_)) => Heard::Nothing,
                }
            }
            WindowEvent::PointerLeft { .. } => {
                self.edge.set(None);
                Heard::Event(event)
            }
            WindowEvent::PointerButton {
                state: ElementState::Pressed,
                button,
                ..
            } => {
                self.knows_release.set(false);
                let Some(edge) = self.edge.get() else {
                    self.pressed.set(self.pressed.get().saturating_add(1));
                    return Heard::Event(event);
                };
                if is_first(button)
                    && let Err(error) = window.drag_resize_window(edge)
                {
                    tracing::warn!(%error, "the window keeps its size");
                }
                self.knows_release.set(true);
                Heard::Nothing
            }
            WindowEvent::PointerButton {
                state: ElementState::Released,
                ..
            } => {
                if self.knows_release.take() {
                    return Heard::Nothing;
                }
                self.pressed.set(self.pressed.get().saturating_sub(1));
                Heard::Event(event)
            }
            _ => Heard::Event(event),
        }
    }

    /// What the page has to hear right after a press with which the system took the mouse.
    pub(super) fn release(&self, press: Option<WindowEvent>) -> Option<WindowEvent> {
        if !self.is_taken.take() {
            return None;
        }
        let mut event = press?;
        let WindowEvent::PointerButton { state, .. } = &mut event else {
            return None;
        };
        *state = ElementState::Released;
        self.pressed.set(self.pressed.get().saturating_sub(1));
        self.knows_release.set(true);
        Some(event)
    }
}

const fn is_first(button: &ButtonSource) -> bool {
    matches!(button, ButtonSource::Mouse(MouseButton::Left))
}

/// The edge or corner of a window of this size that somebody can take hold of here.
fn edge(at: PhysicalPosition<f64>, size: PhysicalSize<u32>, scale: f64) -> Option<ResizeDirection> {
    let (width, height) = (f64::from(size.width), f64::from(size.height));
    let near = |at: f64, end: f64, distance: f64| (at < distance, at >= end - distance);
    let (left, right) = near(at.x, width, EDGE * scale);
    let (top, bottom) = near(at.y, height, EDGE * scale);
    if !(left || right || top || bottom) {
        return None;
    }

    let (near_left, near_right) = near(at.x, width, CORNER * scale);
    let (near_top, near_bottom) = near(at.y, height, CORNER * scale);
    Some(match (near_top, near_bottom, near_left, near_right) {
        (true, _, true, _) => ResizeDirection::NorthWest,
        (true, _, _, true) => ResizeDirection::NorthEast,
        (_, true, true, _) => ResizeDirection::SouthWest,
        (_, true, _, true) => ResizeDirection::SouthEast,
        _ if left => ResizeDirection::West,
        _ if right => ResizeDirection::East,
        _ if top => ResizeDirection::North,
        _ => ResizeDirection::South,
    })
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const SIZE: PhysicalSize<u32> = PhysicalSize::new(1000, 600);

    #[rstest]
    #[case::middle(500.0, 300.0, None)]
    #[case::beside_the_edge(5.0, 300.0, None)]
    #[case::left(4.0, 300.0, Some(ResizeDirection::West))]
    #[case::right(995.0, 300.0, Some(ResizeDirection::East))]
    #[case::top(500.0, 0.0, Some(ResizeDirection::North))]
    #[case::bottom(500.0, 599.0, Some(ResizeDirection::South))]
    #[case::corner(0.0, 0.0, Some(ResizeDirection::NorthWest))]
    #[case::along_the_top(990.0, 2.0, Some(ResizeDirection::NorthEast))]
    #[case::along_the_left(2.0, 590.0, Some(ResizeDirection::SouthWest))]
    #[case::near_a_corner_but_no_edge(990.0, 590.0, None)]
    #[case::other_corner(999.0, 599.0, Some(ResizeDirection::SouthEast))]
    fn an_edge_is_as_wide_as_a_mouse_needs_it(
        #[case] x: f64,
        #[case] y: f64,
        #[case] expected: Option<ResizeDirection>,
    ) {
        assert_eq!(edge(PhysicalPosition::new(x, y), SIZE, 1.0), expected);
    }

    #[test]
    fn it_is_wider_on_a_screen_with_more_pixels() {
        let at = PhysicalPosition::new(8.0, 300.0);

        assert_eq!(edge(at, SIZE, 1.0), None);
        assert_eq!(edge(at, SIZE, 2.0), Some(ResizeDirection::West));
    }

    fn press() -> WindowEvent {
        WindowEvent::PointerButton {
            device_id: None,
            state: ElementState::Pressed,
            position: PhysicalPosition::new(500.0, 10.0),
            primary: true,
            button: ButtonSource::Mouse(MouseButton::Left),
            is_macos_activation_click: false,
        }
    }

    #[test]
    fn the_page_hears_a_release_only_after_the_system_took_the_mouse() {
        let grip = Grip::default();
        assert_eq!(grip.release(Some(press())), None);

        grip.take();
        let release = grip.release(Some(press()));

        assert!(matches!(
            release,
            Some(WindowEvent::PointerButton {
                state: ElementState::Released,
                ..
            })
        ));
        assert_eq!(grip.release(Some(press())), None);
    }
}
