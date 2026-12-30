//! The functions of VA-API.

use std::{
    ffi::{c_char, c_int, c_uint, c_void},
    sync::OnceLock,
};

use super::abi::{Attribute, Display, Id, Image, ImageFormat, Status};
use crate::system::linux::library::functions;

/// Tells what goes on. It is never called: the library would print it otherwise.
type Tell = unsafe extern "C" fn(*mut c_void, *const c_char);

functions! {
    cards = "libva-drm.so.2" {
        display_of_card = b"vaGetDisplayDRM\0": unsafe extern "C" fn(c_int) -> Display,
    }
    va = "libva.so.2" {
        set_info_callback = b"vaSetInfoCallback\0":
            unsafe extern "C" fn(Display, Option<Tell>, *mut c_void) -> Option<Tell>,
        set_error_callback = b"vaSetErrorCallback\0":
            unsafe extern "C" fn(Display, Option<Tell>, *mut c_void) -> Option<Tell>,
        initialize = b"vaInitialize\0":
            unsafe extern "C" fn(Display, *mut c_int, *mut c_int) -> Status,
        terminate = b"vaTerminate\0": unsafe extern "C" fn(Display) -> Status,
        vendor = b"vaQueryVendorString\0": unsafe extern "C" fn(Display) -> *const c_char,
        error = b"vaErrorStr\0": unsafe extern "C" fn(Status) -> *const c_char,
        attributes = b"vaGetConfigAttributes\0":
            unsafe extern "C" fn(Display, i32, i32, *mut Attribute, c_int) -> Status,
        create_config = b"vaCreateConfig\0":
            unsafe extern "C" fn(Display, i32, i32, *mut Attribute, c_int, *mut Id) -> Status,
        destroy_config = b"vaDestroyConfig\0": unsafe extern "C" fn(Display, Id) -> Status,
        create_surfaces = b"vaCreateSurfaces\0": unsafe extern "C" fn(
            Display,
            c_uint,
            c_uint,
            c_uint,
            *mut Id,
            c_uint,
            *mut c_void,
            c_uint,
        ) -> Status,
        destroy_surfaces = b"vaDestroySurfaces\0":
            unsafe extern "C" fn(Display, *mut Id, c_int) -> Status,
        create_context = b"vaCreateContext\0": unsafe extern "C" fn(
            Display,
            Id,
            c_int,
            c_int,
            c_int,
            *mut Id,
            c_int,
            *mut Id,
        ) -> Status,
        destroy_context = b"vaDestroyContext\0": unsafe extern "C" fn(Display, Id) -> Status,
        create_buffer = b"vaCreateBuffer\0": unsafe extern "C" fn(
            Display,
            Id,
            i32,
            c_uint,
            c_uint,
            *mut c_void,
            *mut Id,
        ) -> Status,
        destroy_buffer = b"vaDestroyBuffer\0": unsafe extern "C" fn(Display, Id) -> Status,
        map_buffer = b"vaMapBuffer\0":
            unsafe extern "C" fn(Display, Id, *mut *mut c_void) -> Status,
        unmap_buffer = b"vaUnmapBuffer\0": unsafe extern "C" fn(Display, Id) -> Status,
        begin_picture = b"vaBeginPicture\0": unsafe extern "C" fn(Display, Id, Id) -> Status,
        render_picture = b"vaRenderPicture\0":
            unsafe extern "C" fn(Display, Id, *mut Id, c_int) -> Status,
        end_picture = b"vaEndPicture\0": unsafe extern "C" fn(Display, Id) -> Status,
        sync_surface = b"vaSyncSurface\0": unsafe extern "C" fn(Display, Id) -> Status,
        create_image = b"vaCreateImage\0":
            unsafe extern "C" fn(Display, *mut ImageFormat, c_int, c_int, *mut Image) -> Status,
        derive_image = b"vaDeriveImage\0":
            unsafe extern "C" fn(Display, Id, *mut Image) -> Status,
        destroy_image = b"vaDestroyImage\0": unsafe extern "C" fn(Display, Id) -> Status,
        put_image = b"vaPutImage\0": unsafe extern "C" fn(
            Display,
            Id,
            Id,
            c_int,
            c_int,
            c_uint,
            c_uint,
            c_int,
            c_int,
            c_uint,
            c_uint,
        ) -> Status,
    }
}

/// The library, if this computer has it.
pub(super) fn functions() -> Option<&'static Functions> {
    static FUNCTIONS: OnceLock<Option<Functions>> = OnceLock::new();
    let found = FUNCTIONS.get_or_init(|| {
        Functions::load()
            .inspect_err(|error| tracing::info!(%error, "there is no VA-API"))
            .ok()
    });
    found.as_ref()
}
