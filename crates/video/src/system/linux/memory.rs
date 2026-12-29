//! Memory that is shared with another program or the kernel.

use std::{
    io,
    os::fd::{AsFd, OwnedFd},
    ptr::{self, NonNull},
    slice,
};

use rustix::{
    fs::{MemfdFlags, ftruncate, memfd_create},
    mm::{MapFlags, ProtFlags, mmap, munmap},
};

/// A part of something that is open, as memory. The other side may write to it at any time:
/// whoever reads it knows from the protocol that it does not.
#[derive(Debug)]
pub(super) struct Shared {
    start: NonNull<u8>,
    length: usize,
}

// SAFETY: the memory belongs to nobody's thread, and is only given back when this is dropped.
unsafe impl Send for Shared {}

impl Shared {
    /// Opens a part of it.
    pub(super) fn of(file: impl AsFd, offset: u64, length: usize) -> io::Result<Self> {
        // SAFETY: the system chooses a place where nothing is.
        let start = unsafe {
            mmap(
                ptr::null_mut(),
                length,
                ProtFlags::READ | ProtFlags::WRITE,
                MapFlags::SHARED,
                file,
                offset,
            )?
        };
        let start = NonNull::new(start.cast()).ok_or(io::ErrorKind::OutOfMemory)?;
        Ok(Self { start, length })
    }

    /// New memory that can be given to somebody else.
    pub(super) fn new(length: usize) -> io::Result<(Self, OwnedFd)> {
        let file = memfd_create("veyvox", MemfdFlags::CLOEXEC)?;
        ftruncate(&file, length as u64)?;
        Ok((Self::of(&file, 0, length)?, file))
    }

    pub(super) fn bytes(&self) -> &[u8] {
        // SAFETY: there are so many bytes for as long as this is there.
        unsafe { slice::from_raw_parts(self.start.as_ptr(), self.length) }
    }

    pub(super) fn bytes_mut(&mut self) -> &mut [u8] {
        // SAFETY: as above, and nobody else here has them.
        unsafe { slice::from_raw_parts_mut(self.start.as_ptr(), self.length) }
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        // SAFETY: it is what was opened, and nobody has a part of it any more.
        if let Err(error) = unsafe { munmap(self.start.as_ptr().cast(), self.length) } {
            tracing::debug!(%error, "shared memory stays");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_has_the_file_sees_what_was_written() {
        let (mut own, file) = Shared::new(8192).unwrap();
        own.bytes_mut()[4096] = 7;
        let other = Shared::of(&file, 4096, 4096).unwrap();

        assert_eq!(other.bytes()[0], 7);
    }
}
