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
    let shape = use_memo(move || phone.picture_size(view).unwrap_or(USUAL));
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
