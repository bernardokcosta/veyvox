//! A camera or a shared screen as a part of the page.

use std::rc::Rc;

use dioxus::prelude::*;
use veyvox_call::engine::{Drawn, View};

use super::{Fit, engine::use_engine, use_phone};
use crate::host::use_host;

/// The shape of pictures that nobody has seen yet.
const USUAL: (u32, u32) = (16, 9);

/// The pictures of a view, as large as what they are in. For as long as this is there, they
/// are received as large as they are shown.
#[component]
pub(crate) fn Film(view: View, fit: Fit, #[props(default)] is_mirrored: bool) -> Element {
    rsx! {
        // A key counts only in a list: something else is another one from scratch.
        for view in [view] {
            FilmOf {
                key: "{view:?}",
                view,
                fit,
                is_mirrored,
            }
        }
    }
}

#[component]
fn FilmOf(view: View, fit: Fit, is_mirrored: bool) -> Element {
    let engine = use_engine();
    let host = use_host();
    let phone = use_phone();
    let canvas = use_hook(|| phone.new_canvas());
    let mut element = use_signal(|| None::<Rc<MountedData>>);
    // In pixels of the screen.
    let mut room = use_signal(|| (0.0, 0.0));
    let mut last = use_hook(|| CopyValue::new(USUAL));
    let shape = use_memo(move || {
        if let Some(picture) = phone.picture_size(view)
            && !is_of(picture, *last.peek())
        {
            last.set(picture);
        }
        *last.peek()
    });
    use_effect(use_reactive!(|fit| {
        let longest = longest(room(), shape(), fit);
        phone.draw(
            canvas,
            (longest > 0).then_some(Drawn {
                view,
                longest,
                in_memory: false,
            }),
        );
    }));
    use_drop(move || phone.draw(canvas, None));
    rsx! {
        div {
            class: "w-full h-full overflow-hidden",
            onmounted: move |event| element.set(Some(event.data())),
            onresize: move |event| {
                let (Ok(size), Some(element)) = (event.get_border_box_size(), &*element.peek()) else {
                    return;
                };
                let scale = host.pixels(element);
                let next = (size.width * scale, size.height * scale);
                if *room.peek() != next {
                    room.set(next);
                }
            },
            {engine.pictures(view, fit, is_mirrored)}
        }
    }
}

/// Whether a picture can be one of this shape, made smaller. Somebody sends a picture in several
/// sizes, and which one comes depends on how large it is drawn. The sides of each are whole
/// numbers, so their shapes differ a little: whoever drew by the newest one could be between two
/// of them forever.
fn is_of(picture: (u32, u32), shape: (u32, u32)) -> bool {
    /// How many pixels the sides of a picture lose when they become whole and even.
    const LOST: f64 = 2.5;
    let sides = |(width, height): (u32, u32)| {
        let longer = f64::from(width.max(height).max(1));
        (longer, f64::from(width.min(height)), width >= height)
    };
    let ((longer, shorter, is_wide), (of_longer, of_shorter, is_of_wide)) =
        (sides(picture), sides(shape));
    let is_square = (longer - shorter).abs() <= LOST;
    (is_wide == is_of_wide || is_square)
        && (of_shorter * longer / of_longer - shorter).abs() <= LOST
}

/// How many pixels the longer side of a picture has in a room.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "no screen has so many pixels, and none less than nothing"
)]
fn longest((width, height): (f64, f64), shape: (u32, u32), fit: Fit) -> u32 {
    let (across, down) = (f64::from(shape.0.max(1)), f64::from(shape.1.max(1)));
    let scale = match fit {
        Fit::Whole => (width / across).min(height / down),
        Fit::Filled => (width / across).max(height / down),
    };
    if width <= 0.0 || height <= 0.0 {
        return 0;
    }
    (across.max(down) * scale).round() as u32
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    /// Numbers that are the same every time.
    struct Dice(u64);

    impl Dice {
        fn between(&mut self, least: u32, most: u32) -> u32 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            let number = (self.0 >> 33) % u64::from(most - least + 1);
            least + u32::try_from(number).unwrap()
        }
    }

    /// The sizes that somebody sends, and which of them comes for what is drawn.
    fn sent(whole: (u32, u32), longest: u32) -> (u32, u32) {
        let smaller = |by: u32| (whole.0 / by, whole.1 / by);
        let enough = |size: &(u32, u32)| size.0.max(size.1) >= longest;
        [4, 2]
            .map(smaller)
            .into_iter()
            .find(enough)
            .unwrap_or(whole)
    }

    /// Everybody has another screen and another window.
    #[test]
    fn what_is_asked_for_settles_whatever_is_shown_and_however_large() {
        let mut dice = Dice(7);
        for _ in 0..200_000 {
            let whole = (dice.between(64, 7680), dice.between(64, 7680));
            let side = |dice: &mut Dice| f64::from(dice.between(20, 80_000)) / 10.0;
            let room = (side(&mut dice), side(&mut dice));
            for fit in [Fit::Whole, Fit::Filled] {
                let mut shape = USUAL;
                let mut ask = || {
                    let asked = longest(room, shape, fit);
                    let picture = sent(whole, asked);
                    if !is_of(picture, shape) {
                        shape = picture;
                    }
                    asked
                };
                // The usual shape, that of a small picture, and that of a larger one.
                let _ = (ask(), ask(), ask());
                let settled = [ask(), ask(), ask()];
                assert_eq!(settled, [settled[0]; 3], "{whole:?} in {room:?}, {fit:?}");
            }
        }
    }

    #[rstest]
    #[case::another_screen((1508, 942), false)]
    #[case::upright((848, 1508), false)]
    #[case::the_same((1508, 848), true)]
    #[case::smaller((160, 90), true)]
    fn another_shape_is_seen(#[case] picture: (u32, u32), #[case] expected: bool) {
        assert_eq!(is_of(picture, (1920, 1080)), expected);
    }

    #[rstest]
    #[case::it_fits((1600.0, 900.0), (16, 9), Fit::Whole, 1600)]
    #[case::beside_it_is_nothing((2000.0, 900.0), (16, 9), Fit::Whole, 1600)]
    #[case::it_is_cut_off((2000.0, 900.0), (16, 9), Fit::Filled, 2000)]
    #[case::a_phone_is_upright((1600.0, 900.0), (9, 16), Fit::Whole, 900)]
    #[case::there_is_no_room((0.0, 900.0), (16, 9), Fit::Filled, 0)]
    fn the_longer_side_is_as_long_as_it_is_drawn(
        #[case] room: (f64, f64),
        #[case] shape: (u32, u32),
        #[case] fit: Fit,
        #[case] expected: u32,
    ) {
        assert_eq!(longest(room, shape, fit), expected);
    }
}
