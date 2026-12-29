//! What `ScreenCaptureKit` can capture.

use std::sync::mpsc::channel;

use block2::RcBlock;
use objc2::{AnyThread as _, rc::Retained};
use objc2_foundation::{NSArray, NSError};
use objc2_screen_capture_kit::{SCContentFilter, SCDisplay, SCShareableContent, SCWindow};

use super::{
    place::Place,
    problem::{answer, problem},
};
use crate::Problem;

/// Everything there is at a moment.
pub(super) struct Content(Retained<SCShareableContent>);

impl Content {
    /// Asks for it. Windows that are on no screen can be left out.
    pub(super) fn get(is_visible: bool) -> Result<Self, Problem> {
        let (tell, answers) = channel();
        let handler = RcBlock::new(
            move |content: *mut SCShareableContent, error: *mut NSError| {
                #[expect(unsafe_code, reason = "what a block gets")]
                // SAFETY: one of the two is there, and both live until the block returns.
                let result = unsafe {
                    Retained::retain(content)
                        .ok_or_else(|| error.as_ref().map_or(Problem::Failed, problem))
                };
                let _ = tell.send(result);
            },
        );
        #[expect(unsafe_code, reason = "a call to macOS")]
        // SAFETY: the block may run on any thread: all it has is a sender. What it sends only
        // describes, and is used by nobody else.
        unsafe {
            SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
                true, is_visible, &handler,
            );
        }
        answer(&answers)?.map(Self)
    }

    pub(super) fn screens(&self) -> Vec<Retained<SCDisplay>> {
        #[expect(unsafe_code, reason = "a call to macOS")]
        // SAFETY: it only reads what the object has.
        unsafe { self.0.displays() }.to_vec()
    }

    pub(super) fn windows(&self) -> Vec<Retained<SCWindow>> {
        #[expect(unsafe_code, reason = "a call to macOS")]
        // SAFETY: it only reads what the object has.
        unsafe { self.0.windows() }.to_vec()
    }

    /// What tells `ScreenCaptureKit` to capture this. `None` if it is gone.
    pub(super) fn filter(&self, place: Place) -> Option<Retained<SCContentFilter>> {
        #[expect(unsafe_code, reason = "calls to macOS")]
        // SAFETY: they read what the objects have, which come from the same list.
        unsafe {
            match place {
                Place::Screen(id) => {
                    let screens = self.screens();
                    let screen = screens.iter().find(|screen| screen.displayID() == id)?;
                    Some(SCContentFilter::initWithDisplay_excludingWindows(
                        SCContentFilter::alloc(),
                        screen,
                        &NSArray::new(),
                    ))
                }
                Place::Window(id) => {
                    let windows = self.windows();
                    let window = windows.iter().find(|window| window.windowID() == id)?;
                    Some(SCContentFilter::initWithDesktopIndependentWindow(
                        SCContentFilter::alloc(),
                        window,
                    ))
                }
            }
        }
    }
}
