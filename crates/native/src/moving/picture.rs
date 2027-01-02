//! Moving pictures as a part of the page.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use anyrender::{AntiAliasing, Paint as Brush, PaintScene as _, RenderContext, ResourceId, Scene};
use blitz_dom::node::{ComputedStyles, Widget};
use dioxus::prelude::*;
use dioxus_native::CustomWidgetAttr;
use peniko::{
    Fill, ImageBrush, ImageSampler,
    kurbo::{Affine, Rect, Vec2},
};
use veyvox_ui::Fit;
use veyvox_video::Size;

use super::{
    Subject,
    gallery::{Easel, Paint},
};

/// How a picture is put into its part of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Pose {
    fit: Fit,
    is_mirrored: bool,
}

#[derive(Props, Clone)]
pub struct PictureProps<S: Subject> {
    easel: Rc<RefCell<Easel<S>>>,
    subject: S,
    fit: Fit,
    is_mirrored: bool,
}

impl<S: Subject> PartialEq for PictureProps<S> {
    fn eq(&self, other: &Self) -> bool {
        // There is one easel.
        self.subject == other.subject
            && self.fit == other.fit
            && self.is_mirrored == other.is_mirrored
    }
}

/// Pictures as large as what they are in.
///
/// # Errors
///
/// As every component: what is in it may fail.
#[expect(non_snake_case, clippy::needless_pass_by_value, reason = "a component")]
pub fn Picture<S: Subject>(props: PictureProps<S>) -> Element {
    let pose = Pose {
        fit: props.fit,
        is_mirrored: props.is_mirrored,
    };
    let shared = use_hook(|| Rc::new(Cell::new(pose)));
    shared.set(pose);
    let widget = use_hook(|| {
        props.easel.borrow_mut().look(props.subject);
        CustomWidgetAttr::new(Moving {
            easel: Rc::clone(&props.easel),
            subject: props.subject,
            pose: shared,
            drawn: None,
        })
    });
    rsx! {
        object {
            "data": widget,
            // Another pose has to be drawn, although nothing else of the page changes.
            "data-pose": "{pose:?}",
            // What is pressed is what they are in: a widget keeps the clicks for itself.
            style: "display:block;width:100%;height:100%;pointer-events:none",
        }
    }
}

/// What draws them.
struct Moving<S: Subject> {
    easel: Rc<RefCell<Easel<S>>>,
    subject: S,
    pose: Rc<Cell<Pose>>,
    /// The picture that was drawn last, how large it is, and what the painter has it as.
    drawn: Option<(u64, Size, ResourceId)>,
}

impl<S: Subject> Moving<S> {
    /// The newest picture for the painter.
    fn picture(&mut self, context: &mut dyn RenderContext) -> Option<(Size, ResourceId)> {
        let mut easel = self.easel.borrow_mut();
        let Some(newest) = easel.bring(self.subject) else {
            drop(easel);
            self.forget(context);
            return None;
        };
        if let Some((number, size, id)) = self.drawn
            && number == newest.number
        {
            return Some((size, id));
        }
        let paint = easel.paint(self.subject, newest.size);
        drop(easel);
        let Some(paint) = paint else {
            // Until the next one is there, the last one is better than nothing.
            return self.drawn.map(|(_, size, id)| (size, id));
        };
        let id = context.try_register_custom_resource(match paint {
            Paint::Card(texture) => Box::new(texture),
            Paint::Memory(pixels) => Box::new(pixels),
        });
        self.forget(context);
        let id = id.ok()?;
        self.drawn = Some((newest.number, newest.size, id));
        Some((newest.size, id))
    }

    fn forget(&mut self, context: &mut dyn RenderContext) {
        if let Some((.., id)) = self.drawn.take() {
            context.unregister_resource(id);
        }
    }
}

impl<S: Subject> Drop for Moving<S> {
    /// The page has it no more. What the painter had of it goes with its part of the page.
    fn drop(&mut self) {
        self.easel.borrow_mut().look_away(self.subject);
    }
}

impl<S: Subject> Widget for Moving<S> {
    fn destroy_surfaces(&mut self) {
        // What it was drawn with is gone, and its numbers with it.
        self.drawn = None;
        self.easel.borrow_mut().close(self.subject);
    }

    fn paint(
        &mut self,
        context: &mut dyn RenderContext,
        _: &ComputedStyles,
        width: u32,
        height: u32,
        _: f64,
    ) -> Scene {
        let mut scene = Scene::new();
        if let Some((size, image)) = self.picture(context) {
            let place = place(size, Size::new(width, height), self.pose.get());
            let brush = Brush::Resource(ImageBrush {
                image,
                sampler: ImageSampler::default(),
            });
            let all = Rect::new(0.0, 0.0, f64::from(size.width), f64::from(size.height));
            scene.fill(
                Fill::NonZero,
                place,
                &brush,
                None,
                &all,
                AntiAliasing::default(),
            );
        }
        scene
    }
}

/// Where a picture goes in its part of the page.
fn place(picture: Size, page: Size, pose: Pose) -> Affine {
    let sides = |size: Size| (f64::from(size.width), f64::from(size.height));
    let ((width, height), (page_width, page_height)) = (sides(picture), sides(page));
    let (across, down) = (page_width / width, page_height / height);
    let scale = match pose.fit {
        Fit::Whole => across.min(down),
        Fit::Filled => across.max(down),
    };
    let middle = Vec2::new(
        (page_width - width * scale) / 2.0,
        (page_height - height * scale) / 2.0,
    );
    let place = Affine::translate(middle) * Affine::scale(scale);
    if pose.is_mirrored {
        Affine::translate((page_width, 0.0)) * Affine::scale_non_uniform(-1.0, 1.0) * place
    } else {
        place
    }
}

#[cfg(test)]
mod tests {
    use std::{any::Any, sync::Arc};

    use anyrender::RegisterResourceError;
    use peniko::kurbo::Point;
    use veyvox_call::player::FilmId;
    use veyvox_video::{MemoryPicture, Show, Way};

    use super::*;
    use crate::moving::Gallery;

    /// Has what was given to it, as a painter does until its window is taken away.
    #[derive(Default)]
    struct Painter(Vec<ResourceId>);

    impl RenderContext for Painter {
        fn try_register_custom_resource(
            &mut self,
            _: Box<dyn Any>,
        ) -> Result<ResourceId, RegisterResourceError> {
            let id = ResourceId::new();
            self.0.push(id);
            Ok(id)
        }

        fn unregister_resource(&mut self, id: ResourceId) {
            self.0.retain(|it| *it != id);
        }
    }

    fn moving(gallery: Gallery<FilmId>) -> Moving<FilmId> {
        Moving {
            easel: Rc::new(RefCell::new(Easel::new(gallery, Rc::new(|| {})))),
            subject: FilmId(1),
            pose: Rc::new(Cell::new(Pose {
                fit: Fit::Whole,
                is_mirrored: false,
            })),
            drawn: None,
        }
    }

    #[test]
    fn a_picture_that_waits_is_drawn_again_in_a_new_window() {
        let gallery = Gallery::default();
        let mut show = Show::new(Way::Memory);
        let picture: Arc<dyn veyvox_video::Picture> = Arc::new(MemoryPicture::new(WIDE));
        let place = show.show(&picture, 200).unwrap().unwrap();
        gallery.place(
            FilmId(1),
            Some(&veyvox_call::engine::Place {
                name: place.name,
                width: place.size.width,
                height: place.size.height,
                is_on_card: false,
            }),
        );
        let mut moving = moving(gallery);
        let mut before = Painter::default();
        let (_, first) = moving.picture(&mut before).unwrap();
        assert_eq!(before.0, [first]);

        moving.destroy_surfaces();
        let mut after = Painter::default();
        let (size, second) = moving.picture(&mut after).unwrap();

        assert_eq!(size, WIDE);
        assert_eq!(after.0, [second]);
    }

    /// As when a window changes its size: the call makes other pictures, and the window hears of
    /// them a little too early or too late.
    #[test]
    fn the_last_picture_stays_until_the_next_one_is_there() {
        let gallery = Gallery::default();
        let told = |name: &str, size: Size| veyvox_call::engine::Place {
            name: name.to_owned(),
            width: size.width,
            height: size.height,
            is_on_card: false,
        };
        let picture: Arc<dyn veyvox_video::Picture> = Arc::new(MemoryPicture::new(WIDE));
        let mut show = Show::new(Way::Memory);
        let first = show.show(&picture, 200).unwrap().unwrap();
        gallery.place(FilmId(1), Some(&told(&first.name, first.size)));
        let mut moving = moving(gallery.clone());
        let mut painter = Painter::default();
        let before = moving.picture(&mut painter).unwrap();

        gallery.place(FilmId(1), Some(&told("nothing", SQUARE)));
        for _ in 0..3 {
            assert_eq!(moving.picture(&mut painter), Some(before));
        }

        let second = show.show(&picture, 100).unwrap().unwrap();
        gallery.place(FilmId(1), Some(&told(&second.name, second.size)));
        let (size, after) = moving.picture(&mut painter).unwrap();
        assert_eq!(size, Size::new(100, 50));
        assert_eq!(painter.0, [after]);

        gallery.place(FilmId(1), None);
        assert_eq!(moving.picture(&mut painter), None);
        assert_eq!(painter.0, []);
    }

    const WIDE: Size = Size::new(200, 100);
    const SQUARE: Size = Size::new(100, 100);

    fn corners(fit: Fit, is_mirrored: bool) -> (Point, Point) {
        let place = place(WIDE, SQUARE, Pose { fit, is_mirrored });
        (place * Point::ZERO, place * Point::new(200.0, 100.0))
    }

    #[test]
    fn a_whole_picture_is_in_the_middle() {
        let corners = corners(Fit::Whole, false);

        assert_eq!(corners, (Point::new(0.0, 25.0), Point::new(100.0, 75.0)));
    }

    #[test]
    fn a_picture_that_fills_its_place_is_cut_on_both_sides() {
        let corners = corners(Fit::Filled, false);

        assert_eq!(corners, (Point::new(-50.0, 0.0), Point::new(150.0, 100.0)));
    }

    #[test]
    fn a_mirrored_picture_begins_on_the_right() {
        let corners = corners(Fit::Whole, true);

        assert_eq!(corners, (Point::new(100.0, 25.0), Point::new(0.0, 75.0)));
    }
}
