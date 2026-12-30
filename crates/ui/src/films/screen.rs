//! The pictures of a film as a part of the page.

use std::rc::Rc;

use dioxus::prelude::*;

use super::Film;
use crate::host::use_host;

/// The pictures of a film, as large as what they are in. They are made as large as they are
/// shown.
#[component]
pub(super) fn Screen(film: Film) -> Element {
    let host = use_host();
    let number = use_hook(|| film.new_screen());
    let mut element = use_signal(|| None::<Rc<MountedData>>);
    // In pixels of the screen.
    let mut room = use_signal(|| (0.0, 0.0));
    let shape = use_memo(move || film.now().facts.size);
    use_effect(move || {
        let longest = shape().map_or(0, |shape| longest(room(), shape));
        film.draw(number, longest);
    });
    use_drop(move || film.draw(number, 0));
    let id = *film.id.read();
    let theater = film.theater.peek().clone();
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
            if let Some(id) = id {
                {theater.films.pictures(id)}
            }
        }
    }
}

/// How many pixels the longer side of a picture has in a room that all of it is in.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "no screen has so many pixels, and none less than nothing"
)]
fn longest((width, height): (f64, f64), shape: (u32, u32)) -> u32 {
    if width <= 0.0 || height <= 0.0 {
        return 0;
    }
    let (across, down) = (f64::from(shape.0.max(1)), f64::from(shape.1.max(1)));
    (across.max(down) * (width / across).min(height / down)).round() as u32
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case((400.0, 300.0), (1920, 1080), 400)]
    #[case((400.0, 300.0), (1080, 1920), 300)]
    #[case((0.0, 300.0), (1080, 1920), 0)]
    fn pictures_are_as_large_as_they_are_shown(
        #[case] room: (f64, f64),
        #[case] shape: (u32, u32),
        #[case] expected: u32,
    ) {
        assert_eq!(longest(room, shape), expected);
    }
}
