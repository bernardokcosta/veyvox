//! Which screen or window something is, and how large.

use objc2_core_foundation::{CFArray, CFDictionary, CFRetained, CFString, CFType, CGPoint, CGRect};
use objc2_core_graphics::{
    CGDirectDisplayID, CGDisplayBounds, CGDisplayCopyDisplayMode, CGDisplayIsOnline, CGDisplayMode,
    CGGetDisplaysWithPoint, CGMainDisplayID, CGRectMakeWithDictionaryRepresentation, CGWindowID,
    CGWindowListCopyWindowInfo, CGWindowListOption, kCGWindowBounds,
};

use crate::Size;

const SCREEN: &str = "screen:";
const WINDOW: &str = "window:";

/// Where to capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    Screen(CGDirectDisplayID),
    Window(CGWindowID),
}

impl Place {
    /// What [`Self::id`] made.
    pub(super) fn parse(id: &str) -> Option<Self> {
        let number = |text: &str| text.parse().ok();
        id.strip_prefix(SCREEN)
            .and_then(number)
            .map(Self::Screen)
            .or_else(|| id.strip_prefix(WINDOW).and_then(number).map(Self::Window))
    }

    pub(super) fn id(self) -> String {
        match self {
            Self::Screen(number) => format!("{SCREEN}{number}"),
            Self::Window(number) => format!("{WINDOW}{number}"),
        }
    }

    /// Where it is on the desktop, in points. `None` if it is gone.
    pub(super) fn area(self) -> Option<CGRect> {
        match self {
            Self::Screen(screen) => CGDisplayIsOnline(screen).then(|| CGDisplayBounds(screen)),
            Self::Window(window) => window_area(window),
        }
    }

    /// How large it is, in pixels. `None` if it is gone.
    pub(super) fn size(self) -> Option<Size> {
        let area = self.area()?;
        let screen = match self {
            Self::Screen(screen) => screen,
            Self::Window(_) => screen_at(CGPoint::new(
                area.origin.x + area.size.width / 2.0,
                area.origin.y + area.size.height / 2.0,
            )),
        };
        let scale = scale_of(screen);
        Some(Size::new(
            pixels(area.size.width * scale),
            pixels(area.size.height * scale),
        ))
    }
}

type Window = CFDictionary<CFString, CFType>;

fn window_area(window: CGWindowID) -> Option<CGRect> {
    let found = CGWindowListCopyWindowInfo(CGWindowListOption::OptionIncludingWindow, window)?;
    // SAFETY: that is what the list has, as `CGWindow.h` says.
    let found = unsafe { CFRetained::cast_unchecked::<CFArray<Window>>(found) };
    // SAFETY: a constant of the system.
    let about = found.get(0)?.get(unsafe { kCGWindowBounds })?;
    let mut area = CGRect::default();
    // SAFETY: the place for the numbers lives until the call returns.
    let is_known = unsafe {
        CGRectMakeWithDictionaryRepresentation(about.downcast_ref::<CFDictionary>(), &raw mut area)
    };
    is_known.then_some(area)
}

/// The screen that has this point, or the main one.
fn screen_at(point: CGPoint) -> CGDirectDisplayID {
    let (mut screen, mut count) = (0, 0);
    // SAFETY: there is room for the one screen that it may write, and for the number.
    unsafe { CGGetDisplaysWithPoint(point, 1, &raw mut screen, &raw mut count) };
    if count == 0 {
        CGMainDisplayID()
    } else {
        screen
    }
}

/// How many pixels a point has, each way.
fn scale_of(screen: CGDirectDisplayID) -> f64 {
    let mode = CGDisplayCopyDisplayMode(screen);
    let side = |pixels: usize| u32::try_from(pixels).map_or(1.0, f64::from);
    let points = side(CGDisplayMode::width(mode.as_deref()));
    let pixels = side(CGDisplayMode::pixel_width(mode.as_deref()));
    if points > 0.0 && pixels > 0.0 {
        pixels / points
    } else {
        1.0
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "too much or too little becomes the most or the least there is"
)]
fn pixels(side: f64) -> u32 {
    side.round() as u32
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::a_screen(Place::Screen(69_734_208))]
    #[case::a_window(Place::Window(412))]
    fn a_place_is_found_by_its_id(#[case] place: Place) {
        assert_eq!(Place::parse(&place.id()), Some(place));
    }

    #[rstest]
    #[case::nothing("")]
    #[case::of_another_system("screen:HDMI-1")]
    #[case::of_another_kind("camera:1")]
    fn what_is_no_id_is_no_place(#[case] id: &str) {
        assert_eq!(Place::parse(id), None);
    }
}
