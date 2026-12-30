//! Veyvox: what a finger means besides tapping and scrolling, as in a browser. A finger that
//! rests opens the menu of what is below it, and one on something that is dragged acts as the
//! mouse does.

use std::time::Duration;

use blitz_dom::{BaseDocument, NodeId};
use blitz_traits::events::{BlitzPointerId, PointerCoords};

/// The attribute of what a finger drags.
const DRAGGED: &str = "data-drag";
/// What may lie in it, but is only pressed.
const PRESSED: [&str; 3] = ["button", "a", "input"];
/// How long a finger rests before that means something.
pub(crate) const LONG: Duration = Duration::from_millis(500);
/// A finger that moves farther, in CSS pixels, does something else.
const STEADY: f32 = 10.0;

/// Whether a finger there takes hold of something.
pub(crate) fn is_dragged(doc: &BaseDocument, at: &PointerCoords) -> bool {
    let mut next = doc.hit(at.page_x, at.page_y).map(|hit| hit.node_id);
    while let Some(id) = next {
        let Some(node) = doc.get_node(id) else {
            return false;
        };
        if let Some(element) = node.element_data() {
            let is_drag = |name: &str| name == DRAGGED;
            if element.attrs().iter().any(|it| is_drag(&it.name.local)) {
                return true;
            }
            if PRESSED.contains(&&*element.name.local) {
                return false;
            }
        }
        next = node.parent;
    }
    false
}

/// The element that a menu there would belong to.
pub(crate) fn target(doc: &BaseDocument, at: &PointerCoords) -> Option<NodeId> {
    let hit = doc.hit(at.page_x, at.page_y)?;
    doc.nearest_non_anonymous_ancestor(hit.node_id)
}

/// A finger that rests.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Press {
    number: u64,
    pub(crate) finger: BlitzPointerId,
    pub(crate) at: PointerCoords,
}

/// Follows the fingers.
#[derive(Default)]
pub(crate) struct Touches {
    down: Vec<BlitzPointerId>,
    press: Option<Press>,
    last: u64,
    /// It opened a menu, so nothing else follows from it.
    spent: Option<BlitzPointerId>,
}

impl Touches {
    /// Returns the number that [`Touches::lasted`] wants after [`LONG`].
    pub(crate) fn pressed(&mut self, finger: BlitzPointerId, at: PointerCoords) -> Option<u64> {
        self.lifted(finger);
        self.down.push(finger);
        self.press = None;
        if self.down.len() > 1 {
            return None;
        }
        self.last += 1;
        self.press = Some(Press {
            number: self.last,
            finger,
            at,
        });
        Some(self.last)
    }

    pub(crate) fn moved(&mut self, finger: BlitzPointerId, at: &PointerCoords) {
        let is_away = |press: &mut Press| {
            let (x, y) = (press.at.client_x - at.client_x, press.at.client_y - at.client_y);
            press.finger == finger && x.hypot(y) > STEADY
        };
        self.press.take_if(is_away);
    }

    /// The finger is not there any more.
    pub(crate) fn lifted(&mut self, finger: BlitzPointerId) {
        self.down.retain(|down| *down != finger);
        self.press.take_if(|press| press.finger == finger);
    }

    /// Whether what this finger does is nothing any more.
    pub(crate) fn is_spent(&self, finger: BlitzPointerId) -> bool {
        self.spent == Some(finger)
    }

    /// Some time after a press. Returns it if the finger rested since then.
    pub(crate) fn lasted(&mut self, number: u64) -> Option<Press> {
        let press = self.press.take_if(|press| press.number == number)?;
        self.spent = Some(press.finger);
        Some(press)
    }

    pub(crate) fn forget(&mut self, finger: BlitzPointerId) {
        self.spent.take_if(|spent| *spent == finger);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: BlitzPointerId = BlitzPointerId::finger(1);
    const TWO: BlitzPointerId = BlitzPointerId::finger(2);

    fn at(x: f32, y: f32) -> PointerCoords {
        PointerCoords {
            screen_x: x,
            screen_y: y,
            client_x: x,
            client_y: y,
            page_x: x,
            page_y: y,
        }
    }

    #[test]
    fn a_finger_that_rests_presses_long_and_does_nothing_else_after() {
        let mut touches = Touches::default();
        let number = touches.pressed(ONE, at(5.0, 5.0)).unwrap();
        touches.moved(ONE, &at(9.0, 8.0));
        let press = touches.lasted(number).unwrap();
        assert_eq!((press.finger, press.at.page_x), (ONE, 5.0));
        assert!(touches.is_spent(ONE));
        touches.lifted(ONE);
        touches.forget(ONE);
        assert!(!touches.is_spent(ONE));
    }

    #[test]
    fn a_finger_that_moved_away_or_left_did_not_rest() {
        let mut touches = Touches::default();
        let number = touches.pressed(ONE, at(5.0, 5.0)).unwrap();
        touches.moved(ONE, &at(5.0, 40.0));
        assert!(touches.lasted(number).is_none());
        touches.lifted(ONE);

        let number = touches.pressed(ONE, at(5.0, 5.0)).unwrap();
        touches.lifted(ONE);
        assert!(touches.lasted(number).is_none());
        assert!(!touches.is_spent(ONE));
    }

    #[test]
    fn a_later_press_is_another_one() {
        let mut touches = Touches::default();
        let first = touches.pressed(ONE, at(5.0, 5.0)).unwrap();
        touches.lifted(ONE);
        let second = touches.pressed(TWO, at(5.0, 5.0)).unwrap();
        assert!(touches.lasted(first).is_none());
        assert!(touches.lasted(second).is_some());
    }

    #[test]
    fn two_fingers_do_not_rest() {
        let mut touches = Touches::default();
        let number = touches.pressed(ONE, at(5.0, 5.0)).unwrap();
        assert_eq!(touches.pressed(TWO, at(90.0, 5.0)), None);
        assert!(touches.lasted(number).is_none());
    }
}
