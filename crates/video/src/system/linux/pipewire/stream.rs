//! A stream of pictures from `PipeWire`.
//!
//! The library calls from a thread of its own, on which it does everything else as well. That
//! thread only keeps the newest picture. Whoever wants it holds the thread for the few
//! milliseconds it takes to read it: until then nobody can take the memory away.

use std::{
    cell::UnsafeCell,
    ffi::{CStr, c_char, c_int, c_void},
    os::fd::{IntoRawFd as _, OwnedFd},
    ptr,
    rc::Rc,
    slice,
    sync::Arc,
};

use parking_lot::Mutex;

use super::{
    format::{self, CHOSEN_FORMAT, CROP, Format, HEADER},
    library::{
        self, Buffer, Context, Core, Events, Functions, Header, Hook, Region, SpaBuffer, Stream,
        ThreadLoop,
    },
};
use crate::{
    Picture, Plan, Problem, Size,
    live::Live,
    pixels::{BYTES, Pixels},
    worker::Work,
};

/// What the settings of the system show, and that nothing else is to be shown if what was
/// chosen is gone.
const ABOUT: &CStr = c"{ media.type = Video media.category = Capture media.role = Screen \
    node.dont-reconnect = true }";

/// Pictures come in.
const INPUT: c_int = 0;
/// Connect it, give the memory of pictures as an address, and do not look for something else.
const FLAGS: c_int = 1 | 1 << 2 | 1 << 7;

/// States of a stream.
const FAILED: c_int = -1;
const UNCONNECTED: c_int = 0;

/// The picture, or a part of it, is not as it should be.
const BROKEN_HEADER: u32 = 1 << 1;
const BROKEN_CHUNK: i32 = 1;

static EVENTS: Events = Events {
    version: 0,
    destroy: None,
    state_changed: Some(state_changed),
    control_info: None,
    io_changed: None,
    param_changed: Some(param_changed),
    add_buffer: None,
    remove_buffer: Some(remove_buffer),
    process: Some(process),
    drained: None,
};

/// What the thread of the library has for whoever wants pictures.
struct Newest {
    stream: *mut Stream,
    format: Option<Format>,
    /// The library does not write to it before it is given back. Nothing if there is no newer
    /// one than the last.
    buffer: *mut Buffer,
}

struct Listener {
    functions: &'static Functions,
    newest: Mutex<Newest>,
    work: Arc<Work>,
    hook: UnsafeCell<Hook>,
}

/// An open stream.
pub(super) struct Reception {
    functions: &'static Functions,
    thread: *mut ThreadLoop,
    context: *mut Context,
    core: *mut Core,
    stream: *mut Stream,
    /// The thread of the library has its address.
    listener: Rc<Listener>,
}

impl Reception {
    /// Begins to take the pictures of a node.
    pub(super) fn open(
        remote: OwnedFd,
        node: u32,
        plan: Plan,
        work: &Arc<Work>,
    ) -> Result<Self, Problem> {
        let functions = library::functions().ok_or(Problem::Missing)?;
        let listener = Rc::new(Listener {
            functions,
            newest: Mutex::new(Newest {
                stream: ptr::null_mut(),
                format: None,
                buffer: ptr::null_mut(),
            }),
            work: Arc::clone(work),
            hook: UnsafeCell::new(Hook::EMPTY),
        });
        let mut reception = Self {
            functions,
            thread: ptr::null_mut(),
            context: ptr::null_mut(),
            core: ptr::null_mut(),
            stream: ptr::null_mut(),
            listener,
        };
        reception.connect(remote, node, plan).ok_or_else(|| {
            tracing::warn!("PipeWire does not give the pictures of a screen");
            Problem::Failed
        })?;
        Ok(reception)
    }

    /// `None` if anything of it fails. What was made by then is given back later.
    fn connect(&mut self, remote: OwnedFd, node: u32, plan: Plan) -> Option<()> {
        let made = |is_made: bool| is_made.then_some(());
        let functions = self.functions;
        // SAFETY: the texts end with a zero. Each thing is made of the one before, which was
        // looked at, and lives until this is dropped, as does the listener. The thread is
        // started last, so that nothing is called before all of it is there.
        unsafe {
            self.thread = (functions.thread_loop_new)(c"screen".as_ptr(), ptr::null());
            made(!self.thread.is_null())?;
            let of_thread = (functions.thread_loop_get_loop)(self.thread);
            self.context = (functions.context_new)(of_thread, ptr::null_mut(), 0);
            made(!self.context.is_null())?;
            // It is the library's from here on, also if this fails.
            let remote = remote.into_raw_fd();
            self.core = (functions.context_connect_fd)(self.context, remote, ptr::null_mut(), 0);
            made(!self.core.is_null())?;
            let about = (functions.properties_new_string)(ABOUT.as_ptr());
            self.stream = (functions.stream_new)(self.core, c"Veyvox".as_ptr(), about);
            made(!self.stream.is_null())?;

            self.listener.newest.lock().stream = self.stream;
            let own = Rc::as_ptr(&self.listener).cast_mut().cast::<c_void>();
            let hook = self.listener.hook.get();
            (functions.stream_add_listener)(self.stream, hook, &raw const EVENTS, own);
            let possible = format::possible(plan.rate);
            let mut params = [possible.as_ptr()];
            let list = params.as_mut_ptr();
            made((functions.stream_connect)(self.stream, INPUT, node, FLAGS, list, 1) >= 0)?;
            made((functions.thread_loop_start)(self.thread) >= 0)
        }
    }

    /// Holds the thread of the library while something is done.
    fn holding<T>(&self, work: impl FnOnce() -> T) -> T {
        // SAFETY: the thread is there until this is dropped, and is let go again.
        unsafe { (self.functions.thread_loop_lock)(self.thread) };
        let done = work();
        // SAFETY: as above.
        unsafe { (self.functions.thread_loop_unlock)(self.thread) };
        done
    }
}

impl Live for Reception {
    const IS_ASKED: bool = false;

    fn take(&mut self, plan: Plan) -> Result<Option<Arc<dyn Picture>>, Problem> {
        Ok(self.holding(|| {
            let mut newest = self.listener.newest.lock();
            let buffer = std::mem::replace(&mut newest.buffer, ptr::null_mut());
            if buffer.is_null() {
                return None;
            }
            // SAFETY: the library gave it and has not taken it back, and its thread waits.
            let picture = unsafe { picture(buffer, newest.format, plan) };
            // SAFETY: as above. Nobody has a part of it any more.
            unsafe { (self.functions.stream_queue_buffer)(newest.stream, buffer) };
            picture
        }))
    }
}

impl Drop for Reception {
    fn drop(&mut self) {
        let functions = self.functions;
        // SAFETY: what is null was not made. The thread is stopped first, so that nothing is
        // called any more, and then each thing goes before the one it was made of.
        unsafe {
            if !self.thread.is_null() {
                (functions.thread_loop_stop)(self.thread);
            }
            if !self.stream.is_null() {
                (functions.stream_destroy)(self.stream);
            }
            if !self.core.is_null() {
                (functions.core_disconnect)(self.core);
            }
            if !self.context.is_null() {
                (functions.context_destroy)(self.context);
            }
            if !self.thread.is_null() {
                (functions.thread_loop_destroy)(self.thread);
            }
        }
    }
}

/// The pixels of a buffer, if there are any and they are whole.
///
/// # Safety
///
/// The buffer has to be one that the library gave and has not taken back.
unsafe fn pixels<'a>(buffer: *const SpaBuffer) -> Option<(&'a [u8], usize)> {
    // SAFETY: the lists have as many entries as is said. What is in the memory of a picture
    // does not change before the buffer is given back.
    unsafe {
        if meta::<Header>(buffer, HEADER).is_some_and(|header| header.flags & BROKEN_HEADER != 0) {
            return None;
        }
        let about = &*buffer;
        if about.n_datas == 0 {
            return None;
        }
        let data = &*about.datas;
        if data.start.is_null() || data.chunk.is_null() {
            return None;
        }
        let chunk = data.chunk.read();
        if chunk.flags & BROKEN_CHUNK != 0 || chunk.size == 0 {
            return None;
        }
        let all = slice::from_raw_parts(data.start.cast::<u8>(), data.maxsize as usize);
        let start = (chunk.offset as usize).checked_rem(all.len())?;
        let end = (start + chunk.size as usize).min(all.len());
        Some((&all[start..end], usize::try_from(chunk.stride).ok()?))
    }
}

/// What belongs to a picture besides its pixels.
///
/// # Safety
///
/// As above, and the number has to be that of such a value.
unsafe fn meta<T: Copy>(buffer: *const SpaBuffer, kind: u32) -> Option<T> {
    // SAFETY: the list has as many entries as is said, each with so many bytes.
    unsafe {
        let about = &*buffer;
        if about.n_metas == 0 {
            return None;
        }
        let all = slice::from_raw_parts(about.metas, about.n_metas as usize);
        let found = all.iter().find(|one| one.kind == kind)?;
        let is_whole = !found.data.is_null() && found.size as usize >= size_of::<T>();
        is_whole.then(|| found.data.cast::<T>().read_unaligned())
    }
}

/// # Safety
///
/// As above.
unsafe fn picture(
    buffer: *const Buffer,
    format: Option<Format>,
    plan: Plan,
) -> Option<Arc<dyn Picture>> {
    let format = format?;
    // SAFETY: as whoever calls this says.
    let ((bytes, stride), crop) = unsafe {
        let buffer = (*buffer).content;
        (pixels(buffer)?, meta::<Region>(buffer, CROP))
    };
    let stride = if stride == 0 {
        format.size.width as usize * BYTES
    } else {
        stride
    };
    let (start, size) = shown(crop, format.size, stride);
    let pixels = Pixels {
        bytes: bytes.get(start..)?,
        stride,
        size,
        order: format.order,
    };
    Some(pixels.picture(plan.size_of(size)))
}

/// Where in a picture the window is: compositors give larger pictures than it needs, so that
/// it can change its size.
fn shown(crop: Option<Region>, whole: Size, stride: usize) -> (usize, Size) {
    let inside = crop.and_then(|crop| {
        let (x, y) = (u32::try_from(crop.x).ok()?, u32::try_from(crop.y).ok()?);
        let size = Size::new(crop.width, crop.height);
        let is_inside = x.checked_add(crop.width)? <= whole.width
            && y.checked_add(crop.height)? <= whole.height;
        (is_inside && !size.is_empty()).then_some((x as usize, y as usize, size))
    });
    inside.map_or((0, whole), |(x, y, size)| (y * stride + x * BYTES, size))
}

/// What a listener was given as, for as long as the stream is there.
///
/// # Safety
///
/// It has to be the pointer that was given with the listener.
unsafe fn listener<'a>(own: *mut c_void) -> &'a Listener {
    // SAFETY: the listener is dropped after the stream.
    unsafe { &*own.cast::<Listener>() }
}

unsafe extern "C" fn state_changed(own: *mut c_void, _: c_int, state: c_int, error: *const c_char) {
    // SAFETY: it is what was given with the listener.
    let listener = unsafe { listener(own) };
    if state == FAILED {
        // SAFETY: a text ends with a zero.
        let error = (!error.is_null()).then(|| unsafe { CStr::from_ptr(error) });
        tracing::warn!(?error, "the pictures of a screen end");
    }
    if state == FAILED || state == UNCONNECTED {
        listener.work.has_closed();
    }
}

unsafe extern "C" fn param_changed(own: *mut c_void, id: u32, param: *const u8) {
    if id != CHOSEN_FORMAT || param.is_null() {
        return;
    }
    // SAFETY: it is what was given with the listener. A value begins with its length, which
    // does not count its head.
    let (listener, bytes) = unsafe {
        let length = param.cast::<u32>().read_unaligned() as usize;
        (listener(own), slice::from_raw_parts(param, length + 8))
    };
    let stream = {
        let mut newest = listener.newest.lock();
        newest.format = Format::read(bytes);
        tracing::debug!(format = ?newest.format, "the pictures of a screen");
        newest.stream
    };
    let wanted = format::wanted();
    let mut params = wanted.each_ref().map(Vec::as_ptr);
    // SAFETY: the library copies the parameters before it returns. It calls the other
    // functions of the listener from here, which is why nothing is locked.
    unsafe { (listener.functions.stream_update_params)(stream, params.as_mut_ptr(), 3) };
}

unsafe extern "C" fn remove_buffer(own: *mut c_void, buffer: *mut Buffer) {
    // SAFETY: it is what was given with the listener.
    let mut newest = unsafe { listener(own) }.newest.lock();
    if newest.buffer == buffer {
        newest.buffer = ptr::null_mut();
    }
}

unsafe extern "C" fn process(own: *mut c_void) {
    // SAFETY: it is what was given with the listener.
    let listener = unsafe { listener(own) };
    let functions = listener.functions;
    let mut newest = listener.newest.lock();
    let mut is_new = false;
    loop {
        // SAFETY: this is the thread of the stream. A buffer is given back once, and not
        // looked at afterwards.
        unsafe {
            let buffer = (functions.stream_dequeue_buffer)(newest.stream);
            if buffer.is_null() {
                break;
            }
            let is_whole = pixels((*buffer).content).is_some();
            let old = if is_whole {
                std::mem::replace(&mut newest.buffer, buffer)
            } else {
                buffer
            };
            is_new |= is_whole;
            if !old.is_null() {
                (functions.stream_queue_buffer)(newest.stream, old);
            }
        }
    }
    drop(newest);
    if is_new {
        listener.work.has_picture();
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::nothing_said(None, (0, 100, 50))]
    #[case::a_part(Some((10, 2, 30, 20)), (2 * 400 + 40, 30, 20))]
    #[case::empty(Some((0, 0, 0, 0)), (0, 100, 50))]
    #[case::too_large(Some((80, 0, 30, 20)), (0, 100, 50))]
    #[case::before_the_start(Some((-1, 0, 30, 20)), (0, 100, 50))]
    fn a_window_is_where_the_compositor_says(
        #[case] crop: Option<(i32, i32, u32, u32)>,
        #[case] (start, width, height): (usize, u32, u32),
    ) {
        let crop = crop.map(|(x, y, width, height)| Region {
            x,
            y,
            width,
            height,
        });

        let found = shown(crop, Size::new(100, 50), 400);
        assert_eq!(found, (start, Size::new(width, height)));
    }
}
