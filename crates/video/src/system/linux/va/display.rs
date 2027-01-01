//! A graphics card that encodes, and what belongs to it.

use std::{
    ffi::{CStr, c_int, c_uint, c_void},
    fs::{self, File},
    marker::PhantomData,
    os::fd::AsRawFd as _,
    path::{Path, PathBuf},
    ptr,
    rc::Rc,
    slice,
};

use parking_lot::Mutex;

use super::{
    abi::{
        self, Attribute, CONSTANT_BITRATE, CONSTRAINED_BASELINE, ENCODE, ENCODE_LOW_POWER, HIGH,
        Id, Image, ImageFormat, NONE, NOT_SUPPORTED, PACKED_HEADERS, RATE_CONTROL, RT_FORMAT,
        Status, VARIABLE_BITRATE, YUV420,
    },
    library::{self, Functions},
};
use crate::{Profile, Size};

const CARDS: &str = "/dev/dri";

/// The driver does not do something.
#[derive(Debug, Clone, thiserror::Error)]
#[error("{what}: {why}")]
pub(super) struct Refused {
    what: &'static str,
    why: String,
}

impl Refused {
    pub(super) fn new(what: &'static str, why: impl Into<String>) -> Self {
        Self {
            what,
            why: why.into(),
        }
    }
}

type Result<T> = std::result::Result<T, Refused>;

/// An open graphics card.
pub(super) struct Display {
    functions: &'static Functions,
    handle: abi::Display,
    /// The driver uses it for as long as the card is open.
    _card: File,
}

/// How a card encodes a profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Way {
    profile: i32,
    entry: i32,
    rate_control: u32,
    /// The headers that the program has to write.
    pub(super) packed: u32,
}

impl Display {
    /// The first card that encodes this, and how.
    pub(super) fn find(profile: Profile) -> Result<(Rc<Self>, Way)> {
        let mut why = "none has a driver that encodes".to_owned();
        for path in cards() {
            match Self::open(&path) {
                Ok(display) => {
                    keep(path);
                    if let Some(way) = display.way(profile) {
                        return Ok((Rc::new(display), way));
                    }
                }
                Err(error) => why = error.to_string(),
            }
        }
        Err(Refused::new("a graphics card", why))
    }

    fn open(path: &Path) -> Result<Self> {
        let functions = library::functions().ok_or_else(|| Refused::new("VA-API", "missing"))?;
        let card = File::options().read(true).write(true).open(path);
        let card = card.map_err(|error| Refused::new("a graphics card", error.to_string()))?;
        // SAFETY: the card stays open for as long as the display is used, which nothing does
        // yet. What is null is not used.
        let handle = unsafe {
            let handle = (functions.display_of_card)(card.as_raw_fd());
            if !handle.is_null() {
                (functions.set_info_callback)(handle, None, ptr::null_mut());
                (functions.set_error_callback)(handle, None, ptr::null_mut());
            }
            handle
        };
        if handle.is_null() {
            return Err(Refused::new("a graphics card", "it has no display"));
        }
        // It is given back from here on, as the library wants it even if there is no driver.
        let display = Self {
            functions,
            handle,
            _card: card,
        };
        let (mut major, mut minor) = (0, 0);
        // SAFETY: the places live until the call returns.
        let status = unsafe { (functions.initialize)(handle, &raw mut major, &raw mut minor) };
        display.done("the driver", status)?;
        Ok(display)
    }

    fn done(&self, what: &'static str, status: Status) -> Result<()> {
        if status == 0 {
            return Ok(());
        }
        // SAFETY: it knows a text for every number, which stays and ends with a zero.
        let why = unsafe {
            let text = (self.functions.error)(status);
            (!text.is_null()).then(|| CStr::from_ptr(text).to_string_lossy().into_owned())
        };
        Err(Refused::new(
            what,
            why.unwrap_or_else(|| status.to_string()),
        ))
    }

    /// What the driver calls itself.
    pub(super) fn name(&self) -> String {
        // SAFETY: the text stays for as long as the display, and ends with a zero.
        let name = unsafe {
            let text = (self.functions.vendor)(self.handle);
            (!text.is_null()).then(|| CStr::from_ptr(text).to_string_lossy().into_owned())
        };
        name.map_or_else(|| "VA-API".into(), |name| format!("VA-API ({name})"))
    }

    /// How it encodes a profile, if it does.
    pub(super) fn way(&self, profile: Profile) -> Option<Way> {
        let profile = match profile {
            Profile::ConstrainedBaseline => CONSTRAINED_BASELINE,
            Profile::High => HIGH,
            // What it reads before a picture is another language, which nobody wrote here yet.
            Profile::Hevc => return None,
        };
        [ENCODE, ENCODE_LOW_POWER].into_iter().find_map(|entry| {
            let mut asked =
                [RT_FORMAT, RATE_CONTROL, PACKED_HEADERS].map(|kind| Attribute { kind, value: 0 });
            // SAFETY: it writes to as many places as are given.
            let status = unsafe {
                let (list, count) = (asked.as_mut_ptr(), count(asked.len()));
                (self.functions.attributes)(self.handle, profile, entry, list, count)
            };
            let known = asked.map(|one| {
                let is_known = status == 0 && one.value != NOT_SUPPORTED;
                if is_known { one.value } else { 0 }
            });
            let [format, rates, packed] = known;
            let rate_control = [CONSTANT_BITRATE, VARIABLE_BITRATE]
                .into_iter()
                .find(|way| rates & way != 0)?;
            (format & YUV420 != 0).then_some(Way {
                profile,
                entry,
                rate_control,
                packed: packed & (abi::PACKED_SEQUENCE | abi::PACKED_PICTURE | abi::PACKED_SLICE),
            })
        })
    }

    /// Makes an encoder for pictures of a size, which has to be whole blocks.
    pub(super) fn context(self: &Rc<Self>, way: Way, size: Size) -> Result<Context> {
        let mut context = Context {
            display: Rc::clone(self),
            config: NONE,
            id: NONE,
        };
        let mut wanted = vec![
            Attribute {
                kind: RT_FORMAT,
                value: YUV420,
            },
            Attribute {
                kind: RATE_CONTROL,
                value: way.rate_control,
            },
        ];
        if way.packed != 0 {
            wanted.push(Attribute {
                kind: PACKED_HEADERS,
                value: way.packed,
            });
        }
        // SAFETY: the lists are as long as is said, and all places live until the calls
        // return.
        unsafe {
            let status = (self.functions.create_config)(
                self.handle,
                way.profile,
                way.entry,
                wanted.as_mut_ptr(),
                count(wanted.len()),
                &raw mut context.config,
            );
            self.done("a way to encode", status)?;
            let status = (self.functions.create_context)(
                self.handle,
                context.config,
                size.width.cast_signed(),
                size.height.cast_signed(),
                abi::PROGRESSIVE,
                ptr::null_mut(),
                0,
                &raw mut context.id,
            );
            self.done("an encoder", status)?;
        }
        Ok(context)
    }

    /// Makes places for pictures on the card.
    pub(super) fn surfaces<const COUNT: usize>(
        self: &Rc<Self>,
        size: Size,
    ) -> Result<Surfaces<COUNT>> {
        let mut ids = [NONE; COUNT];
        // SAFETY: the list is as long as is said, and lives until the call returns.
        let status = unsafe {
            (self.functions.create_surfaces)(
                self.handle,
                YUV420,
                size.width,
                size.height,
                ids.as_mut_ptr(),
                count(COUNT).cast_unsigned(),
                ptr::null_mut(),
                0,
            )
        };
        self.done("room for pictures", status)?;
        Ok(Surfaces {
            display: Rc::clone(self),
            ids,
        })
    }

    /// Makes a surface readable for the program as it is. Not every driver can.
    pub(super) fn lent(self: &Rc<Self>, surface: Id, size: Size) -> Result<Lent> {
        let mut about = Image::default();
        // SAFETY: the place lives until the call returns.
        let status = unsafe { (self.functions.derive_image)(self.handle, surface, &raw mut about) };
        self.done("to read a surface", status)?;
        let lent = Lent {
            display: Rc::clone(self),
            about,
            size,
        };
        lent.check()?;
        Ok(lent)
    }

    /// Makes a picture that both the program and the card can read, for those that cannot.
    pub(super) fn image(self: &Rc<Self>, size: Size) -> Result<Lent> {
        let mut format = ImageFormat {
            fourcc: abi::NV12,
            byte_order: abi::LEAST_FIRST,
            bits_per_pixel: 12,
            ..ImageFormat::default()
        };
        let mut about = Image::default();
        // SAFETY: the places live until the call returns.
        let status = unsafe {
            let (width, height) = (size.width.cast_signed(), size.height.cast_signed());
            let place = &raw mut about;
            (self.functions.create_image)(self.handle, &raw mut format, width, height, place)
        };
        self.done("a picture in memory", status)?;
        let image = Lent {
            display: Rc::clone(self),
            about,
            size,
        };
        image.check()?;
        Ok(image)
    }

    fn map<T>(&self, buffer: Id, work: impl FnOnce(*mut c_void) -> T) -> Result<T> {
        let mut start = ptr::null_mut();
        // SAFETY: the place lives until the call returns.
        let status = unsafe { (self.functions.map_buffer)(self.handle, buffer, &raw mut start) };
        self.done("memory of the card", status)?;
        let done = work(start);
        // SAFETY: it was opened, and nobody has a part of it any more.
        let status = unsafe { (self.functions.unmap_buffer)(self.handle, buffer) };
        self.done("memory of the card", status)?;
        Ok(done)
    }

    fn free(&self, buffer: Id) {
        // SAFETY: it takes a number, and nobody uses the buffer afterwards.
        let status = unsafe { (self.functions.destroy_buffer)(self.handle, buffer) };
        if let Err(error) = self.done("a buffer stays", status) {
            tracing::debug!(%error);
        }
    }
}

impl Drop for Display {
    fn drop(&mut self) {
        // SAFETY: everything that was made with it has it, and is gone by now.
        unsafe { (self.functions.terminate)(self.handle) };
    }
}

/// Opens a card once more, for as long as the program runs. A driver leaves things behind in
/// each thread that called it, and the program would end together with such a thread if the
/// driver was gone by then.
fn keep(path: PathBuf) {
    static KEPT: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
    let mut kept = KEPT.lock();
    if !kept.contains(&path)
        && let Ok(display) = Display::open(&path)
    {
        std::mem::forget(display);
        kept.push(path);
    }
}

/// The cards of this computer, for programs that only compute.
fn cards() -> Vec<PathBuf> {
    let entries = fs::read_dir(CARDS).into_iter().flatten().flatten();
    let mut found: Vec<PathBuf> = entries
        .filter(|entry| {
            let name = entry.file_name();
            name.to_str()
                .is_some_and(|name| name.starts_with("renderD"))
        })
        .map(|entry| entry.path())
        .collect();
    found.sort_unstable();
    found
}

fn count(of: usize) -> c_int {
    c_int::try_from(of).unwrap_or(c_int::MAX)
}

/// Something that the card is told about a picture. Its kind belongs to its type.
pub(super) struct Told<'a> {
    kind: i32,
    start: *const c_void,
    length: usize,
    _of: PhantomData<&'a ()>,
}

impl<'a> Told<'a> {
    /// The kind has to be the one that this type belongs to.
    pub(super) fn new<T>(kind: i32, about: &'a T) -> Self {
        Self {
            kind,
            start: ptr::from_ref(about).cast(),
            length: size_of::<T>(),
            _of: PhantomData,
        }
    }

    pub(super) fn bytes(kind: i32, bytes: &'a [u8]) -> Self {
        Self {
            kind,
            start: bytes.as_ptr().cast(),
            length: bytes.len(),
            _of: PhantomData,
        }
    }
}

/// An encoder of the card.
pub(super) struct Context {
    display: Rc<Display>,
    config: Id,
    id: Id,
}

impl Context {
    fn buffer(&self, kind: i32, length: usize, content: *const c_void) -> Result<Id> {
        let mut id = NONE;
        let length = c_uint::try_from(length).unwrap_or(c_uint::MAX);
        let display = &self.display;
        // SAFETY: the content is as long as is said, or nothing, and is copied before the call
        // returns.
        let status = unsafe {
            let (content, place) = (content.cast_mut(), &raw mut id);
            let create = display.functions.create_buffer;
            create(display.handle, self.id, kind, length, 1, content, place)
        };
        display.done("a buffer", status)?;
        Ok(id)
    }

    /// Makes room for what is encoded.
    pub(super) fn coded(&self, length: usize) -> Result<Coded> {
        Ok(Coded {
            display: Rc::clone(&self.display),
            id: self.buffer(abi::CODED, length, ptr::null())?,
        })
    }

    /// Encodes the picture on a surface, and waits for it.
    pub(super) fn encode(&self, surface: Id, told: &[Told<'_>]) -> Result<()> {
        let mut buffers = Vec::with_capacity(told.len());
        let done = told
            .iter()
            .try_for_each(|one| {
                buffers.push(self.buffer(one.kind, one.length, one.start)?);
                Ok(())
            })
            .and_then(|()| self.run(surface, &mut buffers));
        // They belong to the program until the picture is done, also if it is not.
        for buffer in buffers {
            self.display.free(buffer);
        }
        done
    }

    fn run(&self, surface: Id, buffers: &mut [Id]) -> Result<()> {
        let Display {
            functions, handle, ..
        } = *self.display;
        // SAFETY: the list is as long as is said and lives until the call returns. All else
        // are numbers, which the driver knows or refuses.
        unsafe {
            let begun = (functions.begin_picture)(handle, self.id, surface);
            self.display.done("to begin a picture", begun)?;
            let (list, count) = (buffers.as_mut_ptr(), count(buffers.len()));
            let told = (functions.render_picture)(handle, self.id, list, count);
            // One that was begun has to be ended.
            let ended = (functions.end_picture)(handle, self.id);
            self.display.done("what a picture needs", told)?;
            self.display.done("to encode a picture", ended)?;
            let waited = (functions.sync_surface)(handle, surface);
            self.display.done("to wait for a picture", waited)
        }
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        let Display {
            functions, handle, ..
        } = *self.display;
        // SAFETY: they take numbers, and nobody uses what they belong to afterwards.
        unsafe {
            if self.id != NONE {
                (functions.destroy_context)(handle, self.id);
            }
            if self.config != NONE {
                (functions.destroy_config)(handle, self.config);
            }
        }
    }
}

/// Places for pictures on the card.
pub(super) struct Surfaces<const COUNT: usize> {
    display: Rc<Display>,
    pub(super) ids: [Id; COUNT],
}

impl<const COUNT: usize> Drop for Surfaces<COUNT> {
    fn drop(&mut self) {
        let (list, count) = (self.ids.as_mut_ptr(), count(COUNT));
        // SAFETY: the list is as long as is said, and nobody uses them afterwards.
        unsafe { (self.display.functions.destroy_surfaces)(self.display.handle, list, count) };
    }
}

/// A picture that both the program and the card can read.
pub(super) struct Lent {
    display: Rc<Display>,
    about: Image,
    size: Size,
}

/// Its two planes, to write to. Reading them can take very long.
pub(super) struct Lines<'a> {
    pub(super) y: &'a mut [u8],
    pub(super) uv: &'a mut [u8],
    pub(super) y_stride: usize,
    pub(super) uv_stride: usize,
}

impl Lent {
    /// Where the planes begin, and how long their lines and all of it are.
    fn places(&self) -> ([usize; 2], [usize; 2], usize) {
        let [y, uv, _] = self.about.offsets.map(|offset| offset as usize);
        let [y_stride, uv_stride, _] = self.about.strides.map(|stride| stride as usize);
        let colours = self.size.colours().height as usize;
        ([y, uv], [y_stride, uv_stride], uv + uv_stride * colours)
    }

    /// Whether it has the planes that this writes, one after the other.
    fn check(&self) -> Result<()> {
        let ([y, uv], strides, end) = self.places();
        let (width, height) = (self.size.width as usize, self.size.height as usize);
        let is_known = self.about.format.fourcc == abi::NV12
            && strides.into_iter().all(|stride| stride >= width)
            && y + strides[0] * height <= uv
            && end <= self.about.length as usize;
        is_known
            .then_some(())
            .ok_or_else(|| Refused::new("a picture in memory", "it is of another kind"))
    }

    pub(super) fn write(&self, work: impl FnOnce(Lines<'_>)) -> Result<()> {
        let ([y, uv], [y_stride, uv_stride], end) = self.places();
        self.display.map(self.about.buffer, |start| {
            if start.is_null() {
                return;
            }
            // SAFETY: the buffer has as many bytes as the driver says, which was compared, and
            // is written to by nobody else until it is closed.
            let all = unsafe { slice::from_raw_parts_mut(start.cast::<u8>(), end) };
            let (light, colour) = all.split_at_mut(uv);
            work(Lines {
                y: &mut light[y..],
                uv: colour,
                y_stride,
                uv_stride,
            });
        })
    }

    /// Copies it to a surface of the same size.
    pub(super) fn copy_to(&self, surface: Id) -> Result<()> {
        let Size { width, height } = self.size;
        let put = self.display.functions.put_image;
        let (display, image) = (self.display.handle, self.about.id);
        // SAFETY: they are all numbers.
        let status = unsafe {
            put(
                display, surface, image, 0, 0, width, height, 0, 0, width, height,
            )
        };
        self.display.done("to copy a picture to the card", status)
    }
}

impl Drop for Lent {
    fn drop(&mut self) {
        // SAFETY: it takes a number, and nobody uses it afterwards.
        unsafe { (self.display.functions.destroy_image)(self.display.handle, self.about.id) };
    }
}

/// Room for what is encoded.
pub(super) struct Coded {
    display: Rc<Display>,
    pub(super) id: Id,
}

impl Coded {
    /// What was encoded. The picture has to be done.
    pub(super) fn read(&self) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        self.display.map(self.id, |start| {
            let mut next = start.cast::<abi::Segment>().cast_const();
            // SAFETY: the driver gives a list that ends with nothing, and as many bytes with
            // each entry as it says. All of it stays until it is closed.
            while let Some(segment) = unsafe { next.as_ref() } {
                if !segment.bytes.is_null() {
                    // SAFETY: as above.
                    let part =
                        unsafe { slice::from_raw_parts(segment.bytes, segment.length as usize) };
                    bytes.extend_from_slice(part);
                }
                next = segment.next;
            }
        })?;
        Ok(bytes)
    }
}

impl Drop for Coded {
    fn drop(&mut self) {
        self.display.free(self.id);
    }
}
