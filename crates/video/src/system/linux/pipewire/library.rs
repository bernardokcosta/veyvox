//! The functions of `PipeWire`. They are looked for when somebody shares a screen: this
//! program has to start on a computer without them.

use std::{
    ffi::{c_char, c_int, c_void},
    sync::OnceLock,
};

use crate::system::linux::library::functions;

/// Things that only the library looks into.
pub(super) enum Loop {}
pub(super) enum ThreadLoop {}
pub(super) enum Context {}
pub(super) enum Core {}
pub(super) enum Stream {}
pub(super) enum Properties {}

/// `struct pw_buffer`, as far as it is used. Newer versions have more after it.
#[repr(C)]
pub(super) struct Buffer {
    pub(super) content: *mut SpaBuffer,
    user_data: *mut c_void,
    size: u64,
}

/// `struct spa_buffer`.
#[repr(C)]
pub(super) struct SpaBuffer {
    pub(super) n_metas: u32,
    pub(super) n_datas: u32,
    pub(super) metas: *mut Meta,
    pub(super) datas: *mut Data,
}

/// `struct spa_meta`.
#[repr(C)]
pub(super) struct Meta {
    pub(super) kind: u32,
    pub(super) size: u32,
    pub(super) data: *mut c_void,
}

/// `struct spa_data`.
#[repr(C)]
pub(super) struct Data {
    kind: u32,
    flags: u32,
    fd: i64,
    mapoffset: u32,
    pub(super) maxsize: u32,
    pub(super) start: *mut c_void,
    pub(super) chunk: *mut Chunk,
}

/// `struct spa_chunk`.
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Chunk {
    pub(super) offset: u32,
    pub(super) size: u32,
    pub(super) stride: i32,
    pub(super) flags: i32,
}

/// `struct spa_meta_region`: where in the picture the window is.
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Region {
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) width: u32,
    pub(super) height: u32,
}

/// `struct spa_meta_header`, as far as it is used.
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Header {
    pub(super) flags: u32,
}

/// `struct spa_hook`, which only the library writes to.
#[repr(C)]
pub(super) struct Hook([*mut c_void; 6]);

impl Hook {
    pub(super) const EMPTY: Self = Self([std::ptr::null_mut(); 6]);
}

/// `struct pw_stream_events` in its first version, which all later ones still take.
#[repr(C)]
pub(super) struct Events {
    pub(super) version: u32,
    pub(super) destroy: Option<unsafe extern "C" fn(*mut c_void)>,
    pub(super) state_changed:
        Option<unsafe extern "C" fn(*mut c_void, c_int, c_int, *const c_char)>,
    pub(super) control_info: Option<unsafe extern "C" fn(*mut c_void, u32, *const c_void)>,
    pub(super) io_changed: Option<unsafe extern "C" fn(*mut c_void, u32, *mut c_void, u32)>,
    pub(super) param_changed: Option<unsafe extern "C" fn(*mut c_void, u32, *const u8)>,
    pub(super) add_buffer: Option<unsafe extern "C" fn(*mut c_void, *mut Buffer)>,
    pub(super) remove_buffer: Option<unsafe extern "C" fn(*mut c_void, *mut Buffer)>,
    pub(super) process: Option<unsafe extern "C" fn(*mut c_void)>,
    pub(super) drained: Option<unsafe extern "C" fn(*mut c_void)>,
}

functions! {
    library = "libpipewire-0.3.so.0" {
        init = b"pw_init\0": unsafe extern "C" fn(*mut c_int, *mut *mut *mut c_char),
        thread_loop_new = b"pw_thread_loop_new\0":
            unsafe extern "C" fn(*const c_char, *const c_void) -> *mut ThreadLoop,
        thread_loop_destroy = b"pw_thread_loop_destroy\0": unsafe extern "C" fn(*mut ThreadLoop),
        thread_loop_get_loop = b"pw_thread_loop_get_loop\0":
            unsafe extern "C" fn(*mut ThreadLoop) -> *mut Loop,
        thread_loop_start = b"pw_thread_loop_start\0": unsafe extern "C" fn(*mut ThreadLoop) -> c_int,
        thread_loop_stop = b"pw_thread_loop_stop\0": unsafe extern "C" fn(*mut ThreadLoop),
        thread_loop_lock = b"pw_thread_loop_lock\0": unsafe extern "C" fn(*mut ThreadLoop),
        thread_loop_unlock = b"pw_thread_loop_unlock\0": unsafe extern "C" fn(*mut ThreadLoop),
        context_new = b"pw_context_new\0":
            unsafe extern "C" fn(*mut Loop, *mut Properties, usize) -> *mut Context,
        context_destroy = b"pw_context_destroy\0": unsafe extern "C" fn(*mut Context),
        context_connect_fd = b"pw_context_connect_fd\0":
            unsafe extern "C" fn(*mut Context, c_int, *mut Properties, usize) -> *mut Core,
        core_disconnect = b"pw_core_disconnect\0": unsafe extern "C" fn(*mut Core) -> c_int,
        properties_new_string = b"pw_properties_new_string\0":
            unsafe extern "C" fn(*const c_char) -> *mut Properties,
        stream_new = b"pw_stream_new\0":
            unsafe extern "C" fn(*mut Core, *const c_char, *mut Properties) -> *mut Stream,
        stream_destroy = b"pw_stream_destroy\0": unsafe extern "C" fn(*mut Stream),
        stream_add_listener = b"pw_stream_add_listener\0":
            unsafe extern "C" fn(*mut Stream, *mut Hook, *const Events, *mut c_void),
        stream_connect = b"pw_stream_connect\0":
            unsafe extern "C" fn(*mut Stream, c_int, u32, c_int, *mut *const u8, u32) -> c_int,
        stream_update_params = b"pw_stream_update_params\0":
            unsafe extern "C" fn(*mut Stream, *mut *const u8, u32) -> c_int,
        stream_dequeue_buffer = b"pw_stream_dequeue_buffer\0":
            unsafe extern "C" fn(*mut Stream) -> *mut Buffer,
        stream_queue_buffer = b"pw_stream_queue_buffer\0":
            unsafe extern "C" fn(*mut Stream, *mut Buffer) -> c_int,
    }
}

/// The library, if this computer has it.
pub(super) fn functions() -> Option<&'static Functions> {
    static FUNCTIONS: OnceLock<Option<Functions>> = OnceLock::new();
    let found = FUNCTIONS.get_or_init(|| {
        let functions = Functions::load()
            .inspect_err(|error| tracing::warn!(%error, "there is no PipeWire"))
            .ok()?;
        // SAFETY: it takes places for the arguments of the program, and none here.
        unsafe { (functions.init)(std::ptr::null_mut(), std::ptr::null_mut()) };
        Some(functions)
    });
    found.as_ref()
}

#[cfg(test)]
mod tests {
    use std::mem::offset_of;

    use super::*;

    /// As a C compiler says it for the headers of 0.3.48 on a computer of 64 bits.
    #[test]
    fn what_both_sides_have_is_laid_out_as_in_c() {
        assert_eq!(size_of::<SpaBuffer>(), 24);
        assert_eq!(size_of::<Meta>(), 16);
        assert_eq!(size_of::<Data>(), 40);
        assert_eq!(offset_of!(Data, start), 24);
        assert_eq!(size_of::<Chunk>(), 16);
        assert_eq!(size_of::<Hook>(), 48);
        assert_eq!(size_of::<Events>(), 80);
        assert_eq!(offset_of!(Events, process), 64);
    }
}
