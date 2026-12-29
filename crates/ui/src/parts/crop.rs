//! Cutting something out of a picture, such as for the picture of an account.

use dioxus::{
    html::geometry::{PixelsSize, WheelDelta},
    prelude::*,
};
use veyvox_client::files::Outbound;

use super::{Icon, Slider, shapes::CLOSE};
use crate::{
    host::{Area, Shown, use_host},
    layers::{Above, Corner, Dragging, Kind},
    measure,
    parts::use_toasts,
    texts::use_texts,
};

/// How high the place is where the picture is moved around.
const HEIGHT: f64 = 350.0;
const MAX_ZOOM: f64 = 3.0;
/// How far a wheel zooms, by the pixels it scrolls.
const WHEEL: f64 = 1.0 / 200.0;
const LINE: f64 = 40.0;

/// Which part of a picture is seen, and how large.
#[derive(Debug, Clone, Copy, PartialEq)]
struct View {
    /// The picture as it is shown without zoom.
    shown: PixelsSize,
    /// The part that is cut out, on the screen.
    part: PixelsSize,
    zoom: f64,
    /// How far the middle of the picture is from the middle of the part.
    offset: (f64, f64),
}

impl View {
    /// All of the picture in this room, with the largest part of this shape.
    fn new(picture: (u32, u32), room: PixelsSize, aspect: f64) -> Self {
        let (width, height) = (f64::from(picture.0.max(1)), f64::from(picture.1.max(1)));
        let scale = (room.width / width).min(room.height / height);
        let shown = PixelsSize::new(width * scale, height * scale);
        let part = if shown.width > shown.height * aspect {
            PixelsSize::new(shown.height * aspect, shown.height)
        } else {
            PixelsSize::new(shown.width, shown.width / aspect)
        };
        Self {
            shown,
            part,
            zoom: 1.0,
            offset: (0.0, 0.0),
        }
    }

    /// The part never reaches over an edge of the picture.
    fn moved_to(self, (x, y): (f64, f64)) -> Self {
        let most_x = (self.shown.width * self.zoom - self.part.width) / 2.0;
        let most_y = (self.shown.height * self.zoom - self.part.height) / 2.0;
        let offset = (
            x.clamp(-most_x.max(0.0), most_x.max(0.0)),
            y.clamp(-most_y.max(0.0), most_y.max(0.0)),
        );
        Self { offset, ..self }
    }

    /// What is in the middle stays there.
    fn zoomed(self, zoom: f64) -> Self {
        let zoom = zoom.clamp(1.0, MAX_ZOOM);
        let ratio = zoom / self.zoom;
        let (x, y) = self.offset;
        Self { zoom, ..self }.moved_to((x * ratio, y * ratio))
    }

    /// The part in the pixels of the picture.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "both lie within the picture"
    )]
    fn area(self, picture: (u32, u32)) -> Area {
        let scale = f64::from(picture.0) / (self.shown.width * self.zoom);
        let along = |shown: f64, part: f64, offset: f64, side: u32| {
            let from = ((shown * self.zoom - part) / 2.0 - offset) * scale;
            let length = (part * scale).round().clamp(1.0, f64::from(side));
            let from = from.round().clamp(0.0, f64::from(side) - length);
            (from as u32, length as u32)
        };
        let (x, width) = along(self.shown.width, self.part.width, self.offset.0, picture.0);
        let (y, height) = along(
            self.shown.height,
            self.part.height,
            self.offset.1,
            picture.1,
        );
        Area {
            x,
            y,
            width,
            height,
        }
    }
}

/// Lets somebody choose a part of a picture they have on this device.
#[component]
pub(crate) fn Crop(
    file: Outbound,
    title: String,
    /// How many times as wide as high the part is.
    #[props(default = 1.0)]
    aspect: f64,
    #[props(default)] is_round: bool,
    /// The longest side the part keeps, in pixels.
    most: u32,
    /// The part, as WebP.
    ondone: Callback<Vec<u8>>,
    onclose: Callback<()>,
) -> Element {
    let host = use_host();
    let texts = use_texts();
    let toasts = use_toasts();
    let mut picture = use_signal(|| None::<Shown>);
    let mut view = use_signal(|| None::<View>);
    let mut is_busy = use_signal(|| false);
    // Where the mouse and the picture were when it was taken.
    let mut held = use_signal(|| None::<(Corner, (f64, f64))>);

    let (opening, chosen) = (host.clone(), file.clone());
    use_future(move || {
        let (host, file) = (opening.clone(), chosen.clone());
        async move {
            if let Some(shown) = host.open_picture(&file).await {
                picture.set(Some(shown));
            } else {
                toasts.warn(texts.get("errors:generic"));
                onclose.call(());
            }
        }
    });
    let mut room = use_signal(|| None::<PixelsSize>);
    use_effect(move || {
        if let (Some(picture), Some(room)) = (&*picture.read(), room()) {
            view.set(Some(View::new(
                (picture.width, picture.height),
                room,
                aspect,
            )));
        }
    });

    let name = title.clone();
    let apply = move |_| {
        let (Some(shown), Some(view)) = (&*picture.peek(), view()) else {
            return;
        };
        let area = view.area((shown.width, shown.height));
        let part = host.cut_picture(&file, area, Some(most));
        is_busy.set(true);
        spawn(async move {
            if let Some(part) = part.await {
                ondone.call(part);
                onclose.call(());
            } else {
                toasts.warn(texts.get("errors:generic"));
                is_busy.set(false);
            }
        });
    };
    rsx! {
        Above { kind: Kind::Dialog, ondismiss: onclose,
            div { class: "fixed inset-0 z-[210] flex items-center justify-center animate-fade-in",
                div {
                    class: "absolute inset-0 bg-black/85",
                    onclick: move |_| onclose.call(()),
                }
                div {
                    role: "dialog",
                    "aria-modal": "true",
                    "aria-label": name,
                    class: "relative max-w-md w-full mx-4 bg-surface-card rounded-lg shadow-xl animate-slide-up",
                    div { class: "flex items-center justify-between px-4 pt-4",
                        h2 { class: "text-xl font-bold text-txt-primary", {title} }
                        button {
                            r#type: "button",
                            class: "text-txt-tertiary hover:text-txt-primary transition-colors p-1 touch-hit",
                            "aria-label": texts.get("common:actions.close"),
                            onclick: move |_| onclose.call(()),
                            Icon { shape: CLOSE }
                        }
                    }
                    div {
                        "data-drag": "",
                        class: "relative mx-4 mt-3 rounded-lg overflow-hidden bg-surface-base cursor-move",
                        style: "height:{HEIGHT}px",
                        onresize: move |event| {
                            if let Ok(size) = event.get_border_box_size()
                                && *room.peek() != Some(size)
                            {
                                room.set(Some(size));
                            }
                        },
                        onmousedown: move |event| {
                            event.stop_propagation();
                            event.prevent_default();
                            if let Some(view) = *view.peek() {
                                let point = measure::point(&event);
                                held.set(Some((Corner::new(point.x, point.y), view.offset)));
                            }
                        },
                        onwheel: move |event| {
                            event.stop_propagation();
                            let pixels = match event.delta() {
                                WheelDelta::Pixels(delta) => delta.y,
                                WheelDelta::Lines(delta) => delta.y * LINE,
                                WheelDelta::Pages(delta) => delta.y * HEIGHT,
                            };
                            let now = *view.peek();
                            view.set(now.map(|view| view.zoomed(view.zoom - pixels * WHEEL)));
                        },
                        if let (Some(shown), Some(view)) = (&*picture.read(), view()) {
                            Canvas { address: shown.address.clone(), view, is_round }
                        }
                    }
                    if let Some((from, offset)) = held() {
                        Dragging {
                            cursor: "cursor-move",
                            onmove: move |point: Corner| {
                                let there = (offset.0 + point.x - from.x, offset.1 + point.y - from.y);
                                let now = *view.peek();
                                view.set(now.map(|view| view.moved_to(there)));
                            },
                            onend: move |()| held.set(None),
                        }
                    }
                    div { class: "px-4 pt-3 flex items-center gap-3",
                        svg {
                            class: "w-4 h-4 text-txt-tertiary flex-shrink-0",
                            fill: "none",
                            view_box: "0 0 24 24",
                            stroke: "currentColor",
                            stroke_width: "2",
                            path {
                                stroke_linecap: "round",
                                stroke_linejoin: "round",
                                d: "M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0zM10 7v3m0 0v3m0-3h3m-3 0H7",
                            }
                        }
                        Slider {
                            value: view().map_or(1.0, |view| view.zoom),
                            min: 1.0,
                            max: MAX_ZOOM,
                            step: 0.05,
                            name: texts.get("uploads:crop.title"),
                            onchange: move |zoom| {
                                let now = *view.peek();
                                view.set(now.map(|view| view.zoomed(zoom)));
                            },
                        }
                    }
                    div { class: "flex gap-3 p-4",
                        button {
                            r#type: "button",
                            class: "flex-1 py-2.5 text-sm font-medium text-txt-secondary bg-interactive-hover hover:bg-interactive-selected rounded-lg transition-colors touch:min-h-10",
                            onclick: move |_| onclose.call(()),
                            {texts.get("common:actions.cancel")}
                        }
                        button {
                            r#type: "button",
                            class: "flex-1 py-2.5 bg-accent-primary hover:bg-accent-primary/80 text-white text-sm font-medium rounded-lg transition-colors disabled:opacity-50 touch:min-h-10",
                            disabled: is_busy() || view().is_none(),
                            onclick: apply,
                            if is_busy() {
                                {texts.get("uploads:crop.applying")}
                            } else {
                                {texts.get("common:actions.apply")}
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The picture, dark where nothing is cut out.
#[component]
fn Canvas(address: String, view: View, is_round: bool) -> Element {
    let (width, height) = (view.shown.width * view.zoom, view.shown.height * view.zoom);
    let (x, y) = view.offset;
    let part = view.part;
    let radius = if is_round { "50%" } else { "0" };
    rsx! {
        img {
            src: address,
            alt: "",
            class: "absolute max-w-none pointer-events-none",
            style: "width:{width}px;height:{height}px;left:calc(50% + {x - width / 2.0}px);top:calc(50% + {y - height / 2.0}px)",
        }
        div {
            class: "absolute pointer-events-none box-border",
            style: "width:{part.width}px;height:{part.height}px;left:calc(50% - {part.width / 2.0}px);top:calc(50% - {part.height / 2.0}px);border:1px solid rgba(255,255,255,0.5);border-radius:{radius};box-shadow:0 0 0 2000px rgba(0,0,0,0.5)",
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const ROOM: PixelsSize = PixelsSize::new(400.0, 350.0);

    #[rstest]
    #[case::wide((800, 400), 1.0, (200, 0, 400, 400))]
    #[case::high((400, 800), 1.0, (0, 200, 400, 400))]
    #[case::banner((1000, 1000), 2.5, (0, 300, 1000, 400))]
    #[case::one_pixel((1, 1), 1.0, (0, 0, 1, 1))]
    fn at_first_it_is_the_largest_part_in_the_middle(
        #[case] picture: (u32, u32),
        #[case] aspect: f64,
        #[case] (x, y, width, height): (u32, u32, u32, u32),
    ) {
        let area = View::new(picture, ROOM, aspect).area(picture);
        let expected = Area {
            x,
            y,
            width,
            height,
        };
        assert_eq!(area, expected);
    }

    #[test]
    fn the_part_stays_inside_of_the_picture() {
        let picture = (800, 400);
        let view = View::new(picture, ROOM, 1.0);
        let left = view.moved_to((9999.0, 9999.0)).area(picture);
        assert_eq!((left.x, left.y, left.width), (0, 0, 400));
        let right = view.moved_to((-9999.0, 0.0)).area(picture);
        assert_eq!((right.x, right.width), (400, 400));
    }

    #[test]
    fn zoom_makes_the_part_smaller_around_what_is_in_the_middle() {
        let picture = (800, 400);
        let view = View::new(picture, ROOM, 1.0).zoomed(2.0);
        let area = view.area(picture);
        assert_eq!(
            (area.x, area.y, area.width, area.height),
            (300, 100, 200, 200)
        );

        let edge = view.moved_to((-9999.0, 0.0)).zoomed(0.1);
        assert_eq!(edge.zoom, 1.0);
        assert_eq!(edge.area(picture).width, 400);
    }
}
