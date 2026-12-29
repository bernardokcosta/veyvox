//! Which of the two shapes everything has: columns next to each other, or one screen at a
//! time as on a phone.

use std::rc::Rc;

use dioxus::prelude::*;

use crate::{
    host::{Host, use_host},
    layers::Layers,
    measure,
    settings::Settings,
    system::ScreenKeyboard,
    watched::use_watched,
};

/// Below this width the columns have no room, in pixels of the page.
const COLUMNS: f64 = 768.0;
/// A window or screen that is narrower than this is a phone, however small everything is.
const PHONE: f64 = 600.0;
/// Below this width the right column has no room next to the conversation.
const RIGHT_COLUMN: f64 = 1024.0;

/// How everything is laid out.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Layout {
    is_pocket: Memo<bool>,
    is_compact: Memo<bool>,
    is_touched: Signal<bool>,
    keyboard: Signal<ScreenKeyboard>,
}

impl Layout {
    /// One screen at a time.
    pub(crate) fn is_pocket(self) -> bool {
        (self.is_pocket)()
    }

    /// The right column lies over the conversation.
    pub(crate) fn is_compact(self) -> bool {
        (self.is_compact)()
    }

    /// There is a finger and no mouse.
    pub(crate) fn is_touched(self) -> bool {
        (self.is_touched)()
    }

    /// Whether somebody writes with the keyboard of the screen. The page may be smaller for
    /// it, or [covered](Self::covered).
    pub(crate) fn is_writing(self) -> bool {
        self.keyboard.read().is_writing
    }

    /// How much of a page this high lies below that keyboard.
    pub(crate) fn covered(self, height: f64) -> f64 {
        let room = self.keyboard.read().room;
        room.map_or(0.0, |room| (height - measure::length(room)).max(0.0))
    }

    /// Asks again whether there is a mouse.
    pub(crate) fn look(mut self, host: &dyn Host) {
        self.is_touched.set(host.is_touched());
    }

    /// What the styles call it.
    pub(crate) fn viewport(self) -> &'static str {
        if self.is_pocket() {
            "mobile"
        } else {
            "desktop"
        }
    }
}

pub(crate) fn use_layout_provider(settings: Signal<Settings>, layers: Layers) -> Layout {
    let host = use_host();
    let screens = Rc::clone(&host);
    let is_pocket = use_memo(move || {
        let width = layers.size().width;
        is_pocket(
            width,
            settings.read().scale.factor().into(),
            screens.screen(),
        )
    });
    let is_compact = use_memo(move || layers.size().width < RIGHT_COLUMN);
    let is_touched = use_signal(|| host.is_touched());
    let keyboard = use_watched(|| match host.screen_keyboard() {
        Some(keyboard) => keyboard,
        None => tokio::sync::watch::channel(ScreenKeyboard::default()).1,
    });
    use_context_provider(|| Layout {
        is_pocket,
        is_compact,
        is_touched,
        keyboard,
    })
}

pub(crate) fn use_layout() -> Layout {
    use_context()
}

/// `width` is that of the page, everything on which is `scale` times as large as usual.
fn is_pocket(width: f64, scale: f64, screen: Option<(f64, f64)>) -> bool {
    // One on its side is wide enough for columns, but far too low.
    let is_phone = screen.is_some_and(|(width, height)| {
        let short = width.min(height);
        short > 0.0 && short < PHONE
    });
    is_phone || width < COLUMNS || width * scale < PHONE
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::a_computer(1280.0, 1.0, Some((1920.0, 1080.0)), false)]
    #[case::an_app(940.0, 1.0, None, false)]
    #[case::everything_is_large(640.0, 2.0, Some((1920.0, 1080.0)), true)]
    #[case::a_phone(390.0, 1.0, Some((390.0, 844.0)), true)]
    #[case::a_phone_where_everything_is_small(780.0, 0.5, Some((390.0, 844.0)), true)]
    #[case::a_phone_on_its_side(844.0, 1.0, Some((390.0, 844.0)), true)]
    #[case::a_tablet(820.0, 1.0, Some((820.0, 1180.0)), false)]
    #[case::nobody_knows_the_screen(1280.0, 1.0, Some((0.0, 0.0)), false)]
    fn a_phone_shows_one_screen_at_a_time(
        #[case] width: f64,
        #[case] scale: f64,
        #[case] screen: Option<(f64, f64)>,
        #[case] expected: bool,
    ) {
        assert_eq!(is_pocket(width, scale, screen), expected);
    }
}
