//! Memory that two processes have.

use std::{ptr::NonNull, slice, sync::atomic::AtomicU32};

use crate::Problem;

/// Memory that another process can open by its name.
pub(super) struct Pages {
    name: String,
    start: NonNull<u8>,
    length: usize,
    #[expect(dead_code, reason = "keeps the memory")]
    kept: system::Kept,
}

// SAFETY: it is memory, and nothing about it belongs to a thread.
unsafe impl Send for Pages {}
// SAFETY: a shared reference only reads, or uses the number, which is atomic.
unsafe impl Sync for Pages {}

impl Pages {
    /// New memory, with a name that nobody can guess.
    pub(super) fn create(length: usize) -> Result<Self, Problem> {
        let name = new_name();
        let (start, kept) = system::create(&name, length)?;
        Ok(Self {
            name,
            start,
            length,
            kept,
        })
    }

    /// Memory of another process, of at least this length.
    pub(super) fn open(name: &str, length: usize) -> Result<Self, Problem> {
        let (start, kept) = system::open(name, length)?;
        Ok(Self {
            name: name.to_owned(),
            start,
            length,
            kept,
        })
    }

    pub(super) fn name(&self) -> &str {
        &self.name
    }

    /// The number at the start.
    pub(super) fn number(&self) -> &AtomicU32 {
        // SAFETY: the memory begins at a page, which is aligned, is longer than a number, and
        // both processes use it only through this.
        unsafe { self.start.cast().as_ref() }
    }

    fn check(&self, start: usize, length: usize) {
        let is_inside = start
            .checked_add(length)
            .is_some_and(|end| end <= self.length && start >= size_of::<AtomicU32>());
        assert!(is_inside, "a part outside of the memory");
    }

    /// A part of it, which the other process does not write to for as long as it is ours.
    pub(super) fn part(&self, start: usize, length: usize) -> &[u8] {
        self.check(start, length);
        // SAFETY: it is inside of the memory. Bytes can have any value, and that the other
        // process does not write to them is what both agree on with the number.
        unsafe { slice::from_raw_parts(self.start.as_ptr().add(start), length) }
    }

    /// The same, to write to.
    pub(super) fn part_mut(&mut self, start: usize, length: usize) -> &mut [u8] {
        self.check(start, length);
        // SAFETY: as above, and nobody else of this process has it.
        unsafe { slice::from_raw_parts_mut(self.start.as_ptr().add(start), length) }
    }
}

/// Takes memory away that a process left behind when it failed.
pub(super) fn forget(name: &str) {
    system::forget(name);
}

/// A name nobody else has. Every hasher starts with another random number.
pub(crate) fn new_name() -> String {
    use std::hash::{BuildHasher as _, RandomState};

    let random = RandomState::new().hash_one(std::process::id());
    format!("veyvox-{random:016x}")
}

#[cfg(windows)]
mod system {
    use std::ptr::NonNull;

    use windows::{
        Win32::{
            Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE},
            System::Memory::{
                CreateFileMappingW, FILE_MAP_ALL_ACCESS, MEMORY_BASIC_INFORMATION,
                MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, OpenFileMappingW, PAGE_READWRITE,
                UnmapViewOfFile, VirtualQuery,
            },
        },
        core::HSTRING,
    };

    use crate::Problem;

    pub(super) struct Kept {
        mapping: HANDLE,
        view: MEMORY_MAPPED_VIEW_ADDRESS,
    }

    impl Drop for Kept {
        fn drop(&mut self) {
            // SAFETY: both were made for this, and nobody uses them afterwards.
            unsafe {
                let _ = UnmapViewOfFile(self.view);
                let _ = CloseHandle(self.mapping);
            }
        }
    }

    /// Only for programs of the same person that are signed in at the same time.
    fn local(name: &str) -> HSTRING {
        HSTRING::from(format!("Local\\{name}"))
    }

    pub(super) fn create(name: &str, length: usize) -> Result<(NonNull<u8>, Kept), Problem> {
        let length = length as u64;
        let low = |value: u64| u32::try_from(value & u64::from(u32::MAX)).unwrap_or_default();
        // SAFETY: the name lives until the call returns.
        let mapping = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                None,
                PAGE_READWRITE,
                low(length >> 32),
                low(length),
                &local(name),
            )
        };
        map(mapping.map_err(|error| failed(&error))?)
    }

    pub(super) fn open(name: &str, length: usize) -> Result<(NonNull<u8>, Kept), Problem> {
        // SAFETY: as above.
        let mapping = unsafe { OpenFileMappingW(FILE_MAP_ALL_ACCESS.0, false, &local(name)) };
        let (start, kept) = map(mapping.map_err(|_| Problem::Missing)?)?;

        let mut about = MEMORY_BASIC_INFORMATION::default();
        // SAFETY: the place lives until the call returns, and is as large as it says.
        unsafe {
            VirtualQuery(
                Some(kept.view.Value),
                &raw mut about,
                size_of::<MEMORY_BASIC_INFORMATION>(),
            );
        }
        if about.RegionSize < length {
            return Err(Problem::Failed);
        }
        Ok((start, kept))
    }

    /// Windows does it when the last process that uses it ends.
    pub(super) fn forget(_: &str) {}

    fn map(mapping: HANDLE) -> Result<(NonNull<u8>, Kept), Problem> {
        // SAFETY: all of the mapping is asked for.
        let view = unsafe { MapViewOfFile(mapping, FILE_MAP_ALL_ACCESS, 0, 0, 0) };
        let kept = Kept { mapping, view };
        let start = NonNull::new(view.Value.cast()).ok_or(Problem::Failed)?;
        Ok((start, kept))
    }

    fn failed(error: &windows::core::Error) -> Problem {
        tracing::warn!(%error, "there is no memory for pictures");
        Problem::Failed
    }
}

/// The app has the call in its own process here: other apps could not be kept from memory with
/// a name, and Android has none.
#[cfg(target_os = "android")]
mod system {
    use std::{
        alloc::{Layout, alloc_zeroed, dealloc},
        ptr::NonNull,
        sync::{Arc, Weak},
    };

    use parking_lot::Mutex;

    use crate::Problem;

    /// Where memory begins in the other systems.
    const PAGE: usize = 4096;

    static ALL: Mutex<Vec<(String, Weak<Block>)>> = Mutex::new(Vec::new());

    pub(super) struct Block {
        start: NonNull<u8>,
        layout: Layout,
    }

    // SAFETY: it is memory, and `Pages` says who uses it when.
    unsafe impl Send for Block {}
    // SAFETY: as above.
    unsafe impl Sync for Block {}

    impl Drop for Block {
        fn drop(&mut self) {
            // SAFETY: it was made with this, and whoever used it is gone.
            unsafe { dealloc(self.start.as_ptr(), self.layout) };
        }
    }

    pub(super) type Kept = Arc<Block>;

    pub(super) fn create(name: &str, length: usize) -> Result<(NonNull<u8>, Kept), Problem> {
        let layout = Layout::from_size_align(length.max(1), PAGE).map_err(|_| Problem::Failed)?;
        // SAFETY: it is not of size nothing.
        let start = NonNull::new(unsafe { alloc_zeroed(layout) }).ok_or(Problem::Failed)?;
        let block = Arc::new(Block { start, layout });
        let mut all = ALL.lock();
        all.retain(|(_, block)| block.strong_count() > 0);
        all.push((name.to_owned(), Arc::downgrade(&block)));
        Ok((start, block))
    }

    pub(super) fn open(name: &str, length: usize) -> Result<(NonNull<u8>, Kept), Problem> {
        let all = ALL.lock();
        let block = all.iter().find(|(of, _)| of == name);
        let block = block.and_then(|(_, block)| block.upgrade());
        let block = block.ok_or(Problem::Missing)?;
        if block.layout.size() < length {
            return Err(Problem::Failed);
        }
        Ok((block.start, block))
    }

    /// Nothing is left of a process that ended.
    pub(super) fn forget(_: &str) {}
}

#[cfg(all(unix, not(target_os = "android")))]
mod system {
    use std::ptr::{NonNull, null_mut};

    use rustix::{
        fd::OwnedFd,
        fs::{Mode, fstat, ftruncate},
        io::Errno,
        mm::{MapFlags, ProtFlags, mmap, munmap},
        shm,
    };

    use crate::Problem;

    pub(super) struct Kept {
        start: NonNull<u8>,
        length: usize,
        /// Whoever made it takes the name away again.
        name: Option<String>,
    }

    impl Drop for Kept {
        fn drop(&mut self) {
            // SAFETY: it was mapped with this length, and nobody uses it afterwards.
            let _ = unsafe { munmap(self.start.as_ptr().cast(), self.length) };
            if let Some(name) = &self.name {
                let _ = shm::unlink(name.as_str());
            }
        }
    }

    pub(super) fn create(name: &str, length: usize) -> Result<(NonNull<u8>, Kept), Problem> {
        let flags = shm::OFlags::CREATE | shm::OFlags::EXCL | shm::OFlags::RDWR;
        let name = format!("/{name}");
        let made = shm::open(name.as_str(), flags, Mode::RUSR | Mode::WUSR).map_err(failed)?;
        let sized = ftruncate(&made, length as u64);
        let mapped = sized.map_err(failed).and_then(|()| map(&made, length));
        match mapped {
            Ok((start, mut kept)) => {
                kept.name = Some(name);
                Ok((start, kept))
            }
            Err(problem) => {
                let _ = shm::unlink(name.as_str());
                Err(problem)
            }
        }
    }

    pub(super) fn open(name: &str, length: usize) -> Result<(NonNull<u8>, Kept), Problem> {
        let name = format!("/{name}");
        let opened = shm::open(name.as_str(), shm::OFlags::RDWR, Mode::empty())
            .map_err(|_| Problem::Missing)?;
        let is_large_enough = fstat(&opened)
            .is_ok_and(|about| u64::try_from(about.st_size).is_ok_and(|it| it >= length as u64));
        if !is_large_enough {
            return Err(Problem::Failed);
        }
        map(&opened, length)
    }

    pub(super) fn forget(name: &str) {
        let _ = shm::unlink(format!("/{name}"));
    }

    fn map(file: &OwnedFd, length: usize) -> Result<(NonNull<u8>, Kept), Problem> {
        let access = ProtFlags::READ | ProtFlags::WRITE;
        // SAFETY: the system chooses where, so nothing that exists is changed.
        let start = unsafe { mmap(null_mut(), length, access, MapFlags::SHARED, file, 0) };
        let start = NonNull::new(start.map_err(failed)?.cast()).ok_or(Problem::Failed)?;
        let kept = Kept {
            start,
            length,
            name: None,
        };
        Ok((start, kept))
    }

    fn failed(error: Errno) -> Problem {
        tracing::warn!(%error, "there is no memory for pictures");
        Problem::Failed
    }
}
