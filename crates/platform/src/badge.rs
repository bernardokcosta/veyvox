//! How many messages wait, on the icon of the app in the taskbar or the dock.
//!
//! Windows shows a dot, whose number is only read out. macOS and some desktops of Linux
//! show the number.

use raw_window_handle::HasWindowHandle;

use crate::identity::Identity;

/// Edge of the dot, in pixels. Windows makes it fit.
pub(crate) const SIZE: u32 = 16;
/// The colour that notifications have in the app.
const COLOR: [u8; 3] = [253, 164, 175];

/// The number on the icon.
pub struct Badge(crate::system::badge::Shown);

impl Badge {
    /// Nothing shows yet. Needs a tokio runtime.
    #[must_use]
    pub fn new(identity: &Identity) -> Self {
        Self(crate::system::badge::Shown::new(identity))
    }

    /// Shows how many there are; none removes it. `description` says it for whoever does
    /// not see the icon. Only on the thread of the window.
    pub fn show(&mut self, window: &impl HasWindowHandle, count: u32, description: &str) {
        self.0.show(window, count, description);
    }
}

/// A dot with soft edges: red, green, blue and how much of it covers what is below.
#[cfg_attr(
    not(any(windows, test)),
    expect(dead_code, reason = "others show the number")
)]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "small numbers between 0 and 255"
)]
pub(crate) fn dot() -> Vec<u8> {
    let radius = SIZE as f32 / 2.0;
    let place = |at: u32| at as f32 + 0.5 - radius;
    (0..SIZE * SIZE)
        .flat_map(|at| {
            let distance = place(at % SIZE).hypot(place(at / SIZE));
            let cover = (radius - distance + 0.5).clamp(0.0, 1.0);
            let [red, green, blue] = COLOR;
            [red, green, blue, (cover * 255.0).round() as u8]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dot_is_round() {
        let dot = dot();
        let cover = |x: u32, y: u32| dot[((y * SIZE + x) * 4 + 3) as usize];

        assert_eq!(dot.len(), (SIZE * SIZE * 4) as usize);
        assert_eq!((cover(0, 0), cover(8, 8)), (0, 255));
        assert_eq!(cover(0, 7), cover(15, 8));
        assert!((1..255).contains(&cover(2, 2)));
    }
}
