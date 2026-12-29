//! The window: a part of the screen that Java has and Rust draws on.

use std::sync::Arc;

use ndk::native_window::NativeWindow;
use parking_lot::Mutex;
use veyvox_java::{Question, bridge};
use winit_core::{
    cursor::Cursor,
    error::{NotSupportedError, RequestError},
    icon::Icon,
    monitor::{Fullscreen, MonitorHandle},
    window::{
        CursorGrabMode, ImeCapabilities, ImeRequest, ImeRequestError, ResizeDirection, Theme,
        UserAttentionType, Window, WindowButtons, WindowId, WindowLevel, WindowType,
    },
};
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle,
    WindowHandle,
};
use dpi::{PhysicalInsets, PhysicalPosition, PhysicalSize, Position, Size};

use super::queue::Queue;

/// There is one.
pub(crate) const WINDOW: WindowId = WindowId::from_raw(0);
const DOES_NOT: NotSupportedError = NotSupportedError::new("not on Android");

/// What is known of the window at the moment.
#[derive(Debug)]
struct State {
    /// `None` while the app is not on the screen.
    canvas: Option<NativeWindow>,
    size: (u32, u32),
    density: f64,
    covered: u32,
    has_focus: bool,
    is_full: bool,
    ime: Option<ImeCapabilities>,
}

/// What the loop and its window share.
#[derive(Debug)]
pub(crate) struct Shared {
    pub(crate) queue: Queue,
    state: Mutex<State>,
}

impl Shared {
    pub(super) fn new() -> Self {
        Self {
            queue: Queue::default(),
            state: Mutex::new(State {
                canvas: None,
                size: (0, 0),
                density: 1.0,
                covered: 0,
                has_focus: false,
                is_full: false,
                ime: None,
            }),
        }
    }

    pub(super) fn show(&self, canvas: NativeWindow, size: (u32, u32)) {
        let mut state = self.state.lock();
        state.canvas = Some(canvas);
        state.size = size;
    }

    pub(super) fn hide(&self) {
        self.state.lock().canvas = None;
    }

    pub(super) fn is_shown(&self) -> bool {
        self.state.lock().canvas.is_some()
    }

    pub(super) fn resize(&self, width: u32, height: u32) {
        self.state.lock().size = (width, height);
    }

    pub(super) fn set_covered(&self, covered: u32) {
        self.state.lock().covered = covered;
    }

    pub(super) fn set_density(&self, density: f64) {
        self.state.lock().density = density;
    }

    pub(super) fn set_focus(&self, has_focus: bool) {
        self.state.lock().has_focus = has_focus;
    }

    /// How high the part of the window is that the keyboard leaves, in pixels of a page that
    /// is as large as usual. `None` without a keyboard.
    pub(super) fn room(&self) -> Option<f64> {
        let state = self.state.lock();
        let room = state.size.1.saturating_sub(state.covered);
        (state.covered > 0).then(|| f64::from(room) / state.density)
    }
}

#[derive(Debug)]
pub(super) struct View(pub(super) Arc<Shared>);

impl View {
    fn size(&self) -> PhysicalSize<u32> {
        self.0.state.lock().size.into()
    }
}

impl HasDisplayHandle for View {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::android())
    }
}

impl HasWindowHandle for View {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let canvas = self.0.state.lock().canvas.clone();
        let canvas = canvas.ok_or(HandleError::Unavailable)?;
        let raw = canvas.window_handle()?.as_raw();
        #[expect(unsafe_code, reason = "the handle outlives this borrow of the canvas")]
        // SAFETY: the canvas stays with this window until `hide`, which only happens after the
        // renderer gave up its surface: Java waits for that before it takes the canvas away.
        Ok(unsafe { WindowHandle::borrow_raw(raw) })
    }
}

impl Window for View {
    fn id(&self) -> WindowId {
        WINDOW
    }

    fn window_type(&self) -> WindowType {
        WindowType::Window
    }

    fn scale_factor(&self) -> f64 {
        self.0.state.lock().density
    }

    fn request_redraw(&self) {
        self.0.queue.draw();
    }

    fn pre_present_notify(&self) {}

    fn reset_dead_keys(&self) {}

    fn surface_position(&self) -> PhysicalPosition<i32> {
        (0, 0).into()
    }

    fn outer_position(&self) -> Result<PhysicalPosition<i32>, RequestError> {
        Ok((0, 0).into())
    }

    fn set_outer_position(&self, _: Position) {}

    fn surface_size(&self) -> PhysicalSize<u32> {
        self.size()
    }

    fn request_surface_size(&self, _: Size) -> Option<PhysicalSize<u32>> {
        Some(self.size())
    }

    fn outer_size(&self) -> PhysicalSize<u32> {
        self.size()
    }

    /// Bars of the system are beside it, and for the keyboard the page makes room by itself.
    fn safe_area(&self) -> PhysicalInsets<u32> {
        PhysicalInsets::new(0, 0, 0, 0)
    }

    fn set_min_surface_size(&self, _: Option<Size>) {}

    fn set_max_surface_size(&self, _: Option<Size>) {}

    fn surface_resize_increments(&self) -> Option<PhysicalSize<u32>> {
        None
    }

    fn set_surface_resize_increments(&self, _: Option<Size>) {}

    fn set_title(&self, _: &str) {}

    fn set_transparent(&self, _: bool) {}

    fn set_blur(&self, _: bool) {}

    fn set_visible(&self, _: bool) {}

    fn is_visible(&self) -> Option<bool> {
        None
    }

    fn set_resizable(&self, _: bool) {}

    fn is_resizable(&self) -> bool {
        false
    }

    fn set_enabled_buttons(&self, _: WindowButtons) {}

    fn enabled_buttons(&self) -> WindowButtons {
        WindowButtons::all()
    }

    fn set_minimized(&self, _: bool) {}

    fn is_minimized(&self) -> Option<bool> {
        None
    }

    fn set_maximized(&self, _: bool) {}

    fn is_maximized(&self) -> bool {
        false
    }

    fn set_fullscreen(&self, fullscreen: Option<Fullscreen>) {
        let is_full = fullscreen.is_some();
        self.0.state.lock().is_full = is_full;
        bridge::order(&Question::FullScreen { is_full });
    }

    fn fullscreen(&self) -> Option<Fullscreen> {
        let is_full = self.0.state.lock().is_full;
        is_full.then_some(Fullscreen::Borderless(None))
    }

    fn set_decorations(&self, _: bool) {}

    fn is_decorated(&self) -> bool {
        true
    }

    fn set_window_level(&self, _: WindowLevel) {}

    fn set_window_icon(&self, _: Option<Icon>) {}

    /// The keyboard hears of its field in another way: see [`super::text`].
    fn request_ime_update(&self, request: ImeRequest) -> Result<(), ImeRequestError> {
        let ime = &mut self.0.state.lock().ime;
        match request {
            ImeRequest::Enable(enable) => *ime = Some(*enable.capabilities()),
            ImeRequest::Update(_) if ime.is_none() => return Err(ImeRequestError::NotEnabled),
            ImeRequest::Disable => *ime = None,
            _ => {}
        }
        Ok(())
    }

    fn ime_capabilities(&self) -> Option<ImeCapabilities> {
        self.0.state.lock().ime
    }

    fn focus_window(&self) {}

    fn has_focus(&self) -> bool {
        self.0.state.lock().has_focus
    }

    fn request_user_attention(&self, _: Option<UserAttentionType>) {}

    fn set_theme(&self, _: Option<Theme>) {}

    fn theme(&self) -> Option<Theme> {
        None
    }

    fn set_content_protected(&self, _: bool) {}

    fn title(&self) -> String {
        String::new()
    }

    fn set_cursor(&self, _: Cursor) {}

    fn set_cursor_position(&self, _: Position) -> Result<(), RequestError> {
        Err(DOES_NOT.into())
    }

    fn set_cursor_grab(&self, _: CursorGrabMode) -> Result<(), RequestError> {
        Err(DOES_NOT.into())
    }

    fn set_cursor_visible(&self, _: bool) {}

    fn drag_window(&self) -> Result<(), RequestError> {
        Err(DOES_NOT.into())
    }

    fn drag_resize_window(&self, _: ResizeDirection) -> Result<(), RequestError> {
        Err(DOES_NOT.into())
    }

    fn show_window_menu(&self, _: Position) {}

    fn set_cursor_hittest(&self, _: bool) -> Result<(), RequestError> {
        Err(DOES_NOT.into())
    }

    fn current_monitor(&self) -> Option<MonitorHandle> {
        None
    }

    fn available_monitors(&self) -> Box<dyn Iterator<Item = MonitorHandle>> {
        Box::new(std::iter::empty())
    }

    fn primary_monitor(&self) -> Option<MonitorHandle> {
        None
    }

    fn rwh_06_display_handle(&self) -> &dyn HasDisplayHandle {
        self
    }

    fn rwh_06_window_handle(&self) -> &dyn HasWindowHandle {
        self
    }
}
