//! Dragging rows to another place among each other.

use std::{rc::Rc, time::Duration};

use dioxus::{
    html::{
        geometry::{PixelsRect, PixelsVector2D},
        input_data::MouseButton,
    },
    prelude::*,
};
use veyvox_client::time::sleep;

use super::{Dragging, placement::Corner};
use crate::measure;

/// How far the mouse goes before a press is no click any more.
const SLACK: f64 = 4.0;

/// How far from a row something still belongs to it, for the gaps between rows.
const GAP: f64 = 24.0;

/// How far a point is above or below a row, if it is near enough.
fn distance(at: Corner, place: PixelsRect) -> Option<f64> {
    let distance = (place.min_y() - at.y).max(at.y - place.max_y()).max(0.0);
    let is_near = distance < GAP && (place.min_x()..=place.max_x()).contains(&at.x);
    is_near.then_some(distance)
}

/// Rows with the key `K` that can be dragged, and what `T` they can be dropped on.
///
/// Every row says where it is with [`use_row`] and that it was pressed with [`Sorting::press`],
/// what is around them tells of the mouse with [`Sorting::follow`], and [`Sorted`] is
/// somewhere among them.
pub(crate) struct Sorting<K: 'static, T: 'static> {
    rows: Signal<Vec<(K, Rc<MountedData>)>>,
    pressed: Signal<Option<(K, Corner)>>,
    held: Signal<Option<K>>,
    /// Where the mouse holds it.
    at: Signal<Option<Corner>>,
    target: Signal<Option<T>>,
    find: Callback<Over<K>, Option<T>>,
    ondrop: Callback<(K, T)>,
}

impl<K, T> Clone for Sorting<K, T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<K, T> Copy for Sorting<K, T> {}

impl<K, T> PartialEq for Sorting<K, T> {
    fn eq(&self, other: &Self) -> bool {
        self.held == other.held
    }
}

/// Something is held over a row.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Over<K> {
    pub(crate) held: K,
    pub(crate) row: K,
    /// How far down in the row: 0 at its top, 1 at its bottom.
    pub(crate) depth: f64,
}

/// `find` says what a row would be dropped on, if it can be. `ondrop` is told when it is.
pub(crate) fn use_sorting<K, T>(
    find: impl FnMut(Over<K>) -> Option<T> + 'static,
    ondrop: impl FnMut((K, T)) + 'static,
) -> Sorting<K, T>
where
    K: Copy + PartialEq + 'static,
    T: Clone + PartialEq + 'static,
{
    Sorting {
        rows: use_shared(Vec::new),
        pressed: use_shared(|| None),
        held: use_shared(|| None),
        at: use_shared(|| None),
        target: use_shared(|| None),
        find: use_callback(find),
        ondrop: use_callback(ondrop),
    }
}

/// A signal for rows that can also be in a layer, which is no part of the component.
fn use_shared<V: 'static>(first: impl FnOnce() -> V) -> Signal<V> {
    let signal = use_hook(|| Signal::new_in_scope(first(), ScopeId::APP));
    use_drop(move || signal.manually_drop());
    signal
}

/// What a row tells when it is on the screen. It is one of `sorting` for as long as it is
/// there.
pub(crate) fn use_row<K, T>(sorting: Sorting<K, T>, key: K) -> Callback<MountedEvent>
where
    K: Copy + PartialEq + 'static,
    T: 'static,
{
    let mut rows = sorting.rows;
    use_drop(move || {
        // Everything can be gone together.
        if let Ok(mut rows) = rows.try_write() {
            rows.retain(|(row, _)| *row != key);
        }
    });
    use_callback(move |event: MountedEvent| {
        let mut rows = rows.write();
        rows.retain(|(row, _)| *row != key);
        rows.push((key, event.data()));
    })
}

/// How near to an edge rows start to scroll, and how fast they do there at least and at most,
/// for each frame.
const EDGE: f64 = 40.0;
const SLOWEST: f64 = 1.0;
const FASTEST: f64 = 8.0;
const FRAME: Duration = Duration::from_millis(16);

/// How far rows between `top` and `bottom` scroll while the mouse is at `y`.
fn scroll_step(y: f64, top: f64, bottom: f64) -> f64 {
    let speed = |distance: f64| {
        let nearness = 1.0 - distance.clamp(0.0, EDGE) / EDGE;
        SLOWEST + (FASTEST - SLOWEST) * nearness
    };
    if y - top < EDGE {
        -speed(y - top)
    } else if bottom - y < EDGE {
        speed(bottom - y)
    } else {
        0.0
    }
}

/// What the element tells that scrolls the rows when it is on the screen. It scrolls while
/// something is held near its edges.
pub(crate) fn use_edges<K, T>(sorting: Sorting<K, T>) -> Callback<MountedEvent>
where
    K: Copy + PartialEq + 'static,
    T: Clone + PartialEq + 'static,
{
    let mut around = use_signal(|| None::<Rc<MountedData>>);
    let is_held = use_memo(move || sorting.held.read().is_some());
    use_effect(move || {
        let Some(around) = around.peek().clone().filter(|_| is_held()) else {
            return;
        };
        spawn(async move {
            while *is_held.peek() {
                sleep(FRAME).await;
                let Some(at) = *sorting.at.peek() else {
                    continue;
                };
                let (Ok(place), Ok(offset)) = (
                    measure::around(&around).await,
                    around.get_scroll_offset().await,
                ) else {
                    return;
                };
                let step = scroll_step(at.y, place.min_y(), place.max_y());
                if step != 0.0 {
                    let to = PixelsVector2D::new(offset.x, offset.y + step);
                    if around.scroll(to, ScrollBehavior::Instant).await.is_err() {
                        return;
                    }
                    // Other rows are under the mouse now.
                    sorting.go(at).await;
                }
            }
        });
    });
    use_callback(move |event: MountedEvent| around.set(Some(event.data())))
}

impl<K, T> Sorting<K, T>
where
    K: Copy + PartialEq + 'static,
    T: Clone + PartialEq + 'static,
{
    /// A row was pressed. It is dragged as soon as the mouse goes away from there. Of rows
    /// inside of each other it is the innermost, which is told first.
    pub(crate) fn press(mut self, key: K, event: &MouseEvent) {
        if event.trigger_button() == Some(MouseButton::Primary) {
            let at = measure::point(event);
            let at = Corner::new(at.x, at.y);
            let is_told = matches!(*self.pressed.peek(), Some((_, before)) if before == at);
            if !is_told {
                self.pressed.set(Some((key, at)));
            }
        }
    }

    pub(crate) fn follow(mut self, event: &MouseEvent) {
        let Some((key, from)) = *self.pressed.peek() else {
            return;
        };
        if !event.held_buttons().contains(MouseButton::Primary) {
            self.pressed.set(None);
            return;
        }
        let at = measure::point(event);
        if (at.x - from.x).hypot(at.y - from.y) > SLACK {
            self.pressed.set(None);
            self.held.set(Some(key));
        }
    }

    pub(crate) fn is_held(self, key: K) -> bool {
        *self.held.read() == Some(key)
    }

    /// Where it would go now.
    pub(crate) fn target(self) -> Option<T> {
        self.target.cloned()
    }

    async fn go(mut self, at: Corner) {
        self.at.set(Some(at));
        let Some(held) = *self.held.peek() else {
            return;
        };
        let rows = self.rows.peek().clone();
        let mut nearest = None;
        for (row, element) in rows {
            // They can have been scrolled meanwhile.
            let Ok(place) = measure::around(&element).await else {
                continue;
            };
            let Some(distance) = distance(at, place) else {
                continue;
            };
            // Of two around each other it is the inner one.
            let rank = (distance, place.area());
            if nearest.is_none_or(|(_, _, nearest)| rank < nearest) {
                nearest = Some((row, place, rank));
            }
        }
        let found = nearest.and_then(|(row, place, _)| {
            let depth = ((at.y - place.min_y()) / place.height()).clamp(0.0, 1.0);
            self.find.call(Over { held, row, depth })
        });
        if *self.target.peek() != found {
            self.target.set(found);
        }
    }

    fn end(mut self, is_meant: bool) {
        let held = self.held.take();
        let target = self.target.take();
        self.at.set(None);
        if let (true, Some(held), Some(target)) = (is_meant, held, target) {
            self.ondrop.call((held, target));
        }
    }
}

/// Follows the mouse while something is held.
#[component]
pub(crate) fn Sorted<K, T>(sorting: Sorting<K, T>) -> Element
where
    K: Copy + PartialEq + 'static,
    T: Clone + PartialEq + 'static,
{
    if sorting.held.read().is_none() {
        return rsx! {};
    }
    rsx! {
        Dragging {
            cursor: "cursor-grabbing",
            onmove: move |at| {
                spawn(sorting.go(at));
            },
            onend: move |()| sorting.end(true),
            oncancel: move |()| sorting.end(false),
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::at_the_top(100.0, -8.0)]
    #[case::near_the_top(120.0, -4.5)]
    #[case::between(200.0, 0.0)]
    #[case::near_the_bottom(380.0, 4.5)]
    #[case::below(500.0, 8.0)]
    fn rows_scroll_faster_the_nearer_the_mouse_is_to_an_edge(#[case] y: f64, #[case] step: f64) {
        assert!((scroll_step(y, 100.0, 400.0) - step).abs() < 0.001);
    }

    #[rstest]
    #[case::on_it(50.0, 110.0, Some(0.0))]
    #[case::in_the_gap_above(50.0, 90.0, Some(10.0))]
    #[case::in_the_gap_below(50.0, 140.0, Some(10.0))]
    #[case::far_below(50.0, 200.0, None)]
    #[case::beside(130.0, 110.0, None)]
    fn a_gap_belongs_to_the_rows_next_to_it(
        #[case] x: f64,
        #[case] y: f64,
        #[case] expected: Option<f64>,
    ) {
        let row = PixelsRect::new((0.0, 100.0).into(), (100.0, 30.0).into());
        assert_eq!(distance((x, y).into(), row), expected);
    }
}
