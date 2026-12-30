//! Hides a window on Wayland, which has no way to do it.
//!
//! A window is there for as long as its surface has a picture. So the picture is taken
//! away, and the window comes back with the next one that is drawn. The library behind the
//! window knows nothing of that, which works as long as nothing is drawn meanwhile.

use std::{ffi::c_void, ptr::NonNull};

use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use wayland_client::{
    Connection, Proxy,
    backend::{Backend, ObjectId},
    protocol::wl_surface::WlSurface,
};
use wayland_protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;

/// What the desktop forgets about a window that goes away.
#[derive(Debug, Clone, Copy)]
pub struct Known<'a> {
    /// What is written on it.
    pub title: &'a str,
    /// Which app it is of.
    pub app_id: &'a str,
    /// The smallest width and height that it may get.
    pub least: (i32, i32),
}

/// Takes the window away. `false` if it is none of Wayland, so that the system can hide it
/// by itself. `toplevel` is what the library behind the window calls its `xdg_toplevel`.
///
/// The desktop answers with a size, and nothing may be drawn before that.
pub fn hide(
    window: &(impl HasWindowHandle + HasDisplayHandle + ?Sized),
    toplevel: Option<NonNull<c_void>>,
    known: Known<'_>,
) -> bool {
    let (Ok(handle), Ok(display), Some(toplevel)) =
        (window.window_handle(), window.display_handle(), toplevel)
    else {
        return false;
    };
    let (RawWindowHandle::Wayland(handle), RawDisplayHandle::Wayland(display)) =
        (handle.as_raw(), display.as_raw())
    else {
        return false;
    };
    #[expect(
        unsafe_code,
        reason = "the connection belongs to the library of the window"
    )]
    // SAFETY: The window is there, so its connection is, and this does not outlive it.
    let backend = unsafe { Backend::from_foreign_display(display.display.as_ptr().cast()) };
    let connection = Connection::from_backend(backend);
    #[expect(unsafe_code, reason = "both belong to the library of the window")]
    // SAFETY: The handles say what they are, and both are there as long as the window is.
    let objects = unsafe {
        (
            object::<WlSurface>(&connection, handle.surface),
            object::<XdgToplevel>(&connection, toplevel),
        )
    };
    let (Some(surface), Some(toplevel)) = objects else {
        return false;
    };

    surface.attach(None, 0, 0);
    surface.commit();
    // Now it is like a new window: it says what it is, and asks for a size.
    toplevel.set_title(known.title.to_owned());
    toplevel.set_app_id(known.app_id.to_owned());
    toplevel.set_min_size(known.least.0, known.least.1);
    surface.commit();
    if let Err(error) = connection.flush() {
        tracing::warn!(%error, "the window did not go away");
    }
    true
}

/// Something of the connection that this library did not make.
///
/// # Safety
///
/// `pointer` is an object of this kind, of this connection.
#[expect(unsafe_code, reason = "only whoever has the pointer knows what it is")]
unsafe fn object<T: Proxy>(connection: &Connection, pointer: NonNull<c_void>) -> Option<T> {
    // SAFETY: The caller promises it.
    let id = unsafe { ObjectId::from_ptr(T::interface(), pointer.as_ptr().cast()) };
    T::from_id(connection, id.ok()?).ok()
}
