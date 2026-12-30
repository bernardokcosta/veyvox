//! Which screens and windows there are.

use objc2::rc::autoreleasepool;
use objc2_app_kit::NSRunningApplication;
use objc2_core_graphics::CGMainDisplayID;
use objc2_screen_capture_kit::{SCDisplay, SCWindow};

use super::{content::Content, image, permission, place::Place, thumbnail::thumbnails};
use crate::{Image, Problem, Size, Source, SourceKind};

/// The size of the icons of programs.
const ICON: Size = Size::new(32, 32);
/// Where ordinary windows are. The menu bar, the Dock and notes over everything are not.
const ORDINARY: isize = 0;

/// Everything that can be captured, with what is on it.
pub(crate) fn sources() -> Result<Vec<Source>, Problem> {
    autoreleasepool(|_| {
        permission::screen()?;
        let content = Content::get(true)?;
        let mut screens = content.screens();
        // The main one first, the others as they were.
        screens.sort_by_key(|screen| number(screen) != CGMainDisplayID());
        let screens = screens.iter().map(|screen| Source {
            id: Place::Screen(number(screen)).id(),
            name: String::new(),
            kind: SourceKind::Screen,
            thumbnail: None,
            icon: None,
        });
        let windows = content.windows();
        let windows = windows.iter().filter_map(|window| describe(window));
        let mut all: Vec<Source> = screens.chain(windows).collect();
        if all.is_empty() {
            return Err(Problem::Missing);
        }

        let places: Vec<Place> = all.iter().filter_map(|one| Place::parse(&one.id)).collect();
        for (source, thumbnail) in all.iter_mut().zip(thumbnails(&content, &places)) {
            source.thumbnail = thumbnail;
        }
        Ok(all)
    })
}

fn number(screen: &SCDisplay) -> u32 {
    #[expect(unsafe_code, reason = "a call to macOS")]
    // SAFETY: it only reads what the object has.
    unsafe {
        screen.displayID()
    }
}

/// A window that somebody would know.
fn describe(window: &SCWindow) -> Option<Source> {
    #[expect(unsafe_code, reason = "calls to macOS")]
    // SAFETY: they only read what the objects have.
    let (layer, title, program, number) = unsafe {
        let program = window.owningApplication();
        (
            window.windowLayer(),
            window.title(),
            program.map(|program| program.processID()),
            window.windowID(),
        )
    };
    let title = title.filter(|title| !title.is_empty())?;
    (layer == ORDINARY).then(|| Source {
        id: Place::Window(number).id(),
        name: title.to_string(),
        kind: SourceKind::Window,
        thumbnail: None,
        icon: program.and_then(icon),
    })
}

fn icon(program: libc::pid_t) -> Option<Image> {
    let program = NSRunningApplication::runningApplicationWithProcessIdentifier(program)?;
    let icon = program.icon()?;
    #[expect(unsafe_code, reason = "a call to macOS")]
    // SAFETY: nothing is said about where it will be drawn.
    let picture =
        unsafe { icon.CGImageForProposedRect_context_hints(std::ptr::null_mut(), None, None) }?;
    image::draw(&picture, ICON)
}
