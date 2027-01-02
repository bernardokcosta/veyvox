#![cfg_attr(docsrs, feature(doc_cfg))]

//! Event loop, windowing and system integration.
//!
//! ## Feature flags
//!  - `default`: Enables the features listed below.
//!  - `accessibility`: Enables [`accesskit`] accessibility support.
//!  - `hot-reload`: Enables hot-reloading of Dioxus RSX.
//!  - `tracing`: Enables tracing support.

mod application;
mod convert_events;
mod dnd;
mod event;
mod net;
mod touch;
mod window;

#[cfg(all(feature = "accessibility", not(target_os = "android")))]
mod accessibility;
// Veyvox: the app has a view of its own there, see `spoken`.
#[cfg(all(feature = "accessibility", target_os = "android"))]
#[path = "accessibility_android.rs"]
mod accessibility;
#[cfg(feature = "devtools")]
mod devtools;

pub use crate::application::BlitzApplication;
pub use crate::event::{BlitzShellEvent, BlitzShellProxy};
pub use crate::window::{View, WindowConfig};

#[cfg(feature = "data-uri")]
pub use crate::net::DataUriNetProvider;

#[cfg(all(
    feature = "file-dialog",
    any(
        target_os = "windows",
        target_os = "macos",
        target_os = "linux",
        target_os = "dragonfly",
        target_os = "freebsd",
        target_os = "netbsd",
        target_os = "openbsd"
    )
))]
use blitz_traits::shell::FileDialogFilter;
use blitz_traits::shell::ShellProvider;
use std::sync::Arc;
use winit::cursor::{Cursor, CursorIcon};
use winit::dpi::{LogicalPosition, LogicalSize};
pub use winit::event_loop::{ControlFlow, EventLoop, EventLoopProxy};
pub use winit::window::Window;
use winit::window::{ImeCapabilities, ImeEnableRequest, ImeRequest, ImeRequestData};

#[derive(Default)]
pub struct Config {
    pub stylesheets: Vec<String>,
    pub base_url: Option<String>,
}

/// Build an event loop for the application
pub fn create_default_event_loop() -> EventLoop {
    let mut ev_builder = EventLoop::builder();
    #[cfg(target_os = "android")]
    {
        use winit::platform::android::EventLoopBuilderExtAndroid;
        ev_builder.with_android_app(current_android_app());
    }

    let event_loop = ev_builder.build().unwrap();
    event_loop.set_control_flow(ControlFlow::Wait);

    event_loop
}

/// Veyvox: who keeps the text that is copied. Windows lets only one at a time look at it, so an app
/// that does so itself takes it away from `winit`, which then pastes nothing.
pub trait TextClipboard: Send + Sync {
    /// Calls this with the text, from any thread and at any time, if there is one.
    fn read(&self, then: Box<dyn FnOnce(String) + Send>);
    fn write(&self, text: String);
}

pub(crate) static TEXT_CLIPBOARD: std::sync::OnceLock<Box<dyn TextClipboard>> =
    std::sync::OnceLock::new();

/// Veyvox: says who that is. Only the first one counts.
pub fn set_text_clipboard(clipboard: Box<dyn TextClipboard>) {
    let _ = TEXT_CLIPBOARD.set(clipboard);
}

/// Veyvox: a keyboard on the screen that has a copy of what somebody writes in.
pub trait ScreenKeyboard: Send + Sync {
    /// Called with every picture. `None` if nobody writes.
    fn writes_in(&self, field: Option<blitz_dom::FocussedText>);
    /// Somebody touched the field that has the focus already.
    fn is_wanted(&self);
}

pub(crate) static KEYBOARD: std::sync::OnceLock<Box<dyn ScreenKeyboard>> =
    std::sync::OnceLock::new();

/// Veyvox: says who that is. Only the first one counts.
pub fn set_screen_keyboard(keyboard: Box<dyn ScreenKeyboard>) {
    let _ = KEYBOARD.set(keyboard);
}

/// Veyvox: whoever reads the page aloud on a system where the window is not one of `winit`.
#[cfg(feature = "accessibility")]
pub trait ScreenReader: Send + Sync {
    /// The page may have changed. It is only described if somebody listens.
    fn changed(&self, describe: &mut dyn FnMut() -> accesskit::TreeUpdate);
    /// What is being read, if a frame has to be drawn around it.
    fn frame(&self) -> Option<ReaderFrame>;
}

/// Veyvox: the frame around what is being read aloud.
#[cfg(feature = "accessibility")]
#[derive(Clone, Copy, Debug)]
pub struct ReaderFrame {
    pub node: accesskit::NodeId,
    pub color: peniko::Color,
    /// In pixels of the screen.
    pub width: f64,
}

#[cfg(feature = "accessibility")]
pub(crate) static SCREEN_READER: std::sync::OnceLock<Box<dyn ScreenReader>> =
    std::sync::OnceLock::new();

/// Veyvox: says who that is. Only the first one counts.
#[cfg(feature = "accessibility")]
pub fn set_screen_reader(reader: Box<dyn ScreenReader>) {
    let _ = SCREEN_READER.set(reader);
}

#[cfg(target_os = "android")]
static ANDROID_APP: std::sync::OnceLock<android_activity::AndroidApp> = std::sync::OnceLock::new();

#[cfg(target_os = "android")]
#[cfg_attr(docsrs, doc(cfg(target_os = "android")))]
/// Set the current [`AndroidApp`](android_activity::AndroidApp).
pub fn set_android_app(app: android_activity::AndroidApp) {
    ANDROID_APP.set(app).unwrap()
}

#[cfg(target_os = "android")]
#[cfg_attr(docsrs, doc(cfg(target_os = "android")))]
/// Get the current [`AndroidApp`](android_activity::AndroidApp).
/// This will panic if the android activity has not been setup with [`set_android_app`].
pub fn current_android_app() -> android_activity::AndroidApp {
    ANDROID_APP.get().unwrap().clone()
}

pub struct BlitzShellProvider {
    window: Arc<dyn Window>,
    proxy: BlitzShellProxy,
    doc_id: usize,
}
impl BlitzShellProvider {
    pub fn new(window: Arc<dyn Window>, proxy: BlitzShellProxy, doc_id: usize) -> Self {
        Self {
            window,
            proxy,
            doc_id,
        }
    }
}

impl ShellProvider for BlitzShellProvider {
    fn request_redraw(&self) {
        self.proxy.send_event(BlitzShellEvent::RequestRedraw {
            doc_id: self.doc_id,
        });
    }
    fn set_cursor(&self, icon: Option<CursorIcon>) {
        match icon {
            Some(icon) => {
                self.window.set_cursor_visible(true);
                self.window.set_cursor(Cursor::Icon(icon));
            }
            None => {
                self.window.set_cursor(Cursor::Icon(CursorIcon::Default));
                self.window.set_cursor_visible(false)
            }
        }
    }
    fn set_window_title(&self, title: String) {
        self.window.set_title(&title);
    }
    fn set_ime_enabled(&self, is_enabled: bool) {
        if is_enabled {
            let _ = self.window.request_ime_update(ImeRequest::Enable(
                // Without the capability a cursor area is ignored, and the candidates of an input
                // method open in a corner of the screen.
                ImeEnableRequest::new(
                    ImeCapabilities::new().with_cursor_area(),
                    ImeRequestData::default().with_cursor_area(
                        LogicalPosition::new(0.0, 0.0).into(),
                        LogicalSize::new(0.0, 0.0).into(),
                    ),
                )
                .unwrap(),
            ));
        } else {
            let _ = self.window.request_ime_update(ImeRequest::Disable);
        }
    }
    fn set_ime_cursor_area(&self, x: f32, y: f32, width: f32, height: f32) {
        let _ = self.window.request_ime_update(ImeRequest::Update(
            ImeRequestData::default().with_cursor_area(
                LogicalPosition::new(x, y).into(),
                LogicalSize::new(width, height).into(),
            ),
        ));
    }

    fn request_window_close(&self) {
        self.proxy.send_event(BlitzShellEvent::CloseWindow {
            window_id: self.window.id(),
        });
    }
    fn set_window_minimized(&self, minimized: bool) {
        self.window.set_minimized(minimized);
    }
    fn set_window_maximized(&self, maximized: bool) {
        self.window.set_maximized(maximized);
    }
    fn is_window_maximized(&self) -> bool {
        self.window.is_maximized()
    }
    fn set_window_decorations(&self, decorations: bool) {
        self.window.set_decorations(decorations);
    }
    fn drag_window(&self) {
        let _ = self.window.drag_window();
    }

    #[cfg(feature = "devtools")]
    fn open_devtools(&self, doc_id: usize) {
        self.proxy
            .send_event(BlitzShellEvent::OpenDevtools { doc_id });
    }

    fn request_clipboard_text(&self) -> Result<(), blitz_traits::shell::ClipboardError> {
        self.proxy
            .send_event(BlitzShellEvent::RequestClipboardText {
                window_id: self.window.id(),
            });
        Ok(())
    }

    fn set_clipboard_text(&self, text: String) -> Result<(), blitz_traits::shell::ClipboardError> {
        self.proxy
            .send_event(BlitzShellEvent::SetClipboardText { text });
        Ok(())
    }

    #[cfg(all(
        feature = "file-dialog",
        any(
            target_os = "windows",
            target_os = "macos",
            target_os = "linux",
            target_os = "dragonfly",
            target_os = "freebsd",
            target_os = "netbsd",
            target_os = "openbsd"
        )
    ))]
    fn open_file_dialog(
        &self,
        multiple: bool,
        filter: Option<FileDialogFilter>,
    ) -> Vec<std::path::PathBuf> {
        let mut dialog = rfd::FileDialog::new();
        if let Some(FileDialogFilter { name, extensions }) = filter {
            dialog = dialog.add_filter(&name, &extensions);
        }
        let files = if multiple {
            dialog.pick_files()
        } else {
            dialog.pick_file().map(|file| vec![file])
        };
        files.unwrap_or_default()
    }
}
