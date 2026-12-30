//! Where the window is, so that it is there again next time.

use dioxus_native::winit::{
    dpi::{LogicalPosition, LogicalSize, PhysicalPosition, Position},
    monitor::MonitorHandle,
    window::Window,
};
use serde::{Deserialize, Serialize};

/// Its name among the things that are kept.
pub(super) const NAME: &str = "window";
/// How large the window is at first.
pub(crate) const SIZE: LogicalSize<f64> = LogicalSize::new(1280.0, 800.0);
/// It never gets smaller than this.
pub(crate) const LEAST_SIZE: LogicalSize<f64> = LogicalSize::new(940.0, 500.0);

/// Size and place of the window.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Place {
    /// In the units in which the system counts all screens together.
    corner: Option<(i32, i32)>,
    /// In the units of the page. Always as it is when the window is not maximized.
    width: f64,
    height: f64,
    is_maximized: bool,
}

impl Default for Place {
    fn default() -> Self {
        Self {
            corner: None,
            width: SIZE.width,
            height: SIZE.height,
            is_maximized: false,
        }
    }
}

/// A screen, in the same units as the corner of a window.
#[derive(Debug, Clone, Copy)]
struct Screen {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

impl Place {
    /// Reads what was kept. Whatever cannot be is as at first.
    pub(crate) fn read(kept: Option<&str>) -> Self {
        let place: Self = kept
            .and_then(|kept| serde_json::from_str(kept).ok())
            .unwrap_or_default();
        Self {
            width: place.width.max(LEAST_SIZE.width),
            height: place.height.max(LEAST_SIZE.height),
            ..place
        }
    }

    pub(super) fn written(&self) -> Option<String> {
        serde_json::to_string(self).ok()
    }

    pub(crate) const fn size(&self) -> LogicalSize<f64> {
        LogicalSize::new(self.width, self.height)
    }

    pub(super) const fn is_maximized(&self) -> bool {
        self.is_maximized
    }

    /// Where the window is now. One that is maximized, or fills the screen, has no size of
    /// its own: the one before stays.
    pub(super) fn of(window: &dyn Window, before: Self) -> Self {
        if window.is_minimized() == Some(true) || window.fullscreen().is_some() {
            return before;
        }
        if window.is_maximized() {
            return Self {
                is_maximized: true,
                ..before
            };
        }
        let scale = window.scale_factor();
        let size = window.surface_size().to_logical::<f64>(scale);
        Self {
            // Wayland does not say it.
            corner: window
                .outer_position()
                .ok()
                .map(|corner| units(corner, scale)),
            width: size.width,
            height: size.height,
            is_maximized: false,
        }
    }

    /// Puts a window where it was, if there still is a screen, or leaves it where the
    /// system wants it.
    pub(super) fn restore(&self, window: &dyn Window) {
        let screens: Vec<_> = window
            .available_monitors()
            .filter_map(|monitor| screen(&monitor))
            .collect();
        let Some((x, y)) = self.corner_on(&screens) else {
            return;
        };
        let corner: Position = if cfg!(target_os = "macos") {
            LogicalPosition::new(x, y).into()
        } else {
            PhysicalPosition::new(x, y).into()
        };
        window.set_outer_position(corner);
        // The size follows the scale of the screen on which the window is now.
        let _ = window.request_surface_size(self.size().into());
    }

    /// The corner, if somebody can see something of the window there.
    fn corner_on(&self, screens: &[Screen]) -> Option<(i32, i32)> {
        /// So much of the window has to be there to be able to move it.
        const LEAST: i32 = 48;
        let (x, y) = self.corner?;
        #[expect(clippy::cast_possible_truncation, reason = "no window is that wide")]
        let right = x.saturating_add(self.width as i32);
        screens
            .iter()
            .any(|screen| {
                let is_beside = right < screen.x + LEAST || x > screen.x + screen.width - LEAST;
                // The bar on top is what moves it.
                let is_away = y < screen.y - LEAST || y > screen.y + screen.height - LEAST;
                !is_beside && !is_away
            })
            .then_some((x, y))
    }
}

/// macOS counts all screens in the same points, and the others in pixels.
fn units(place: PhysicalPosition<i32>, scale: f64) -> (i32, i32) {
    if cfg!(target_os = "macos") {
        let place = place.to_logical::<i32>(scale);
        (place.x, place.y)
    } else {
        (place.x, place.y)
    }
}

fn screen(monitor: &MonitorHandle) -> Option<Screen> {
    let (x, y) = units(monitor.position()?, monitor.scale_factor());
    let size = monitor.current_video_mode()?.size();
    let size = PhysicalPosition::new(size.width, size.height).cast::<i32>();
    let (width, height) = units(size, monitor.scale_factor());
    Some(Screen {
        x,
        y,
        width,
        height,
    })
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const LEFT: Screen = Screen {
        x: -1920,
        y: 0,
        width: 1920,
        height: 1080,
    };
    const MAIN: Screen = Screen { x: 0, ..LEFT };

    #[rstest]
    #[case::in_the_middle((100, 100), true)]
    #[case::on_the_other_screen((-1500, 40), true)]
    #[case::over_the_edge((1800, 1000), true)]
    #[case::too_far_right((1900, 100), false)]
    #[case::below((100, 1070), false)]
    #[case::above((100, -200), false)]
    #[case::on_a_screen_that_is_gone((4000, 100), false)]
    fn a_window_is_only_put_where_somebody_can_see_it(
        #[case] corner: (i32, i32),
        #[case] is_kept: bool,
    ) {
        let place = Place {
            corner: Some(corner),
            ..Place::default()
        };
        assert_eq!(place.corner_on(&[LEFT, MAIN]), is_kept.then_some(corner));
    }

    #[test]
    fn a_place_is_the_same_after_it_was_kept() {
        let place = Place {
            corner: Some((-5, 7)),
            width: 1000.5,
            height: 700.0,
            is_maximized: true,
        };
        assert_eq!(Place::read(place.written().as_deref()), place);
    }

    #[rstest]
    #[case::nothing(None, SIZE)]
    #[case::nonsense(Some("{ nonsense"), SIZE)]
    #[case::too_small(Some(r#"{ "width": 10, "height": 10 }"#), LEAST_SIZE)]
    fn what_makes_no_sense_opens_a_usual_window(
        #[case] kept: Option<&str>,
        #[case] size: LogicalSize<f64>,
    ) {
        assert_eq!(Place::read(kept).size(), size);
        assert_eq!(Place::read(kept).corner_on(&[MAIN]), None);
    }
}
