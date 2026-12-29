//! What is on screens and windows at the moment.

use std::{
    ffi::c_void,
    ptr::NonNull,
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant},
};

use block2::RcBlock;
use objc2::available;
use objc2_core_foundation::{CFRetained, CGRect};
use objc2_core_graphics::{CGImage, CGWindowID, CGWindowListOption};
use objc2_foundation::NSError;
use objc2_screen_capture_kit::SCScreenshotManager;

use super::{content::Content, image, place::Place, screen};
use crate::{Image, Size};

/// How large the pictures are.
const SIZE: Size = Size::new(320, 180);
/// How long all of them may take together. A program that hangs has none.
const PATIENCE: Duration = Duration::from_secs(3);

/// A picture of each place, or none where there is none.
pub(super) fn thumbnails(content: &Content, places: &[Place]) -> Vec<Option<Image>> {
    if available!(macos = 14.0) {
        #[expect(
            clippy::needless_collect,
            reason = "all are asked before the first is waited for"
        )]
        let asked: Vec<_> = places.iter().map(|place| ask(content, *place)).collect();
        let until = Instant::now() + PATIENCE;
        return asked
            .into_iter()
            .map(|answers| super::problem::answer_until(&answers?, until)?)
            .collect();
    }

    let create = find();
    places
        .iter()
        .map(|place| create.and_then(|create| take(create, *place)))
        .collect()
}

/// Asks `ScreenCaptureKit`, which has pictures without a stream since macOS 14.
fn ask(content: &Content, place: Place) -> Option<Receiver<Option<Image>>> {
    let size = place.size()?.fit_into(SIZE);
    let filter = content.filter(place)?;
    let configuration = screen::still(place, size);
    let (tell, answers) = channel();
    let handler = RcBlock::new(move |picture: *mut CGImage, _: *mut NSError| {
        #[expect(unsafe_code, reason = "what a block gets")]
        // SAFETY: if it is there, it lives until the block returns.
        let picture = unsafe { picture.as_ref() };
        let _ = tell.send(picture.and_then(|picture| image::draw(picture, size)));
    });
    #[expect(unsafe_code, reason = "a call to macOS")]
    // SAFETY: the class is there from macOS 14 on. The block may run on any thread: all it has
    // is a sender of plain bytes.
    unsafe {
        SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
            &filter,
            &configuration,
            Some(&handler),
        );
    }
    Some(answers)
}

type Create = unsafe extern "C-unwind" fn(
    CGRect,
    CGWindowListOption,
    CGWindowID,
    u32,
) -> Option<NonNull<CGImage>>;

/// Without shadows, and with one pixel for each point.
const PLAIN: u32 = 1 | 1 << 4;

/// What there was before. The headers of today do not have it any more, so it is found by name.
fn find() -> Option<Create> {
    #[expect(unsafe_code, reason = "a function that is found by name")]
    // SAFETY: the name ends with a zero, and that is how `CGWindow.h` declared it.
    unsafe {
        let found = libc::dlsym(libc::RTLD_DEFAULT, c"CGWindowListCreateImage".as_ptr());
        NonNull::new(found).map(|found| std::mem::transmute::<NonNull<c_void>, Create>(found))
    }
}

fn take(create: Create, place: Place) -> Option<Image> {
    let (list, window) = match place {
        Place::Screen(_) => (CGWindowListOption::OptionOnScreenOnly, 0),
        Place::Window(window) => (CGWindowListOption::OptionIncludingWindow, window),
    };
    let area = place.area()?;
    #[expect(unsafe_code, reason = "a call to macOS")]
    // SAFETY: it takes numbers, and what it makes is ours.
    let picture =
        unsafe { create(area, list, window, PLAIN).map(|made| CFRetained::from_raw(made)) }?;
    image::draw(&picture, place.size()?.fit_into(SIZE))
}
