//! Pictures as macOS has them.

use std::{any::Any, ffi::c_void, ptr::NonNull, slice, sync::Arc};

use objc2_core_foundation::{CFRetained, CFString};
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferGetBaseAddressOfPlane, CVPixelBufferGetBytesPerRowOfPlane,
    CVPixelBufferGetHeight, CVPixelBufferGetHeightOfPlane, CVPixelBufferGetPixelFormatType,
    CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress, kCVImageBufferYCbCrMatrix_ITU_R_709_2,
    kCVImageBufferYCbCrMatrixKey, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
    kCVReturnSuccess,
};

use crate::{
    MemoryPicture, Part, Picture, PlanesMut, Size, Unreadable, matrix, nv12::Joined,
    nv12::separate, scale,
};

/// How the pixels are that everything here asks for: NV12, not over the whole range.
pub(super) const FORMAT: u32 = kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange;

/// A picture in a `CVPixelBuffer`, which `VideoToolbox` and Metal take as it is.
pub struct BufferPicture {
    buffer: CFRetained<CVPixelBuffer>,
    /// Which part of the buffer it shows.
    part: Part,
    size: Size,
}

// SAFETY: a buffer can be kept and given back by every thread, and nobody writes to one that
// became a picture.
unsafe impl Send for BufferPicture {}
// SAFETY: the same.
unsafe impl Sync for BufferPicture {}

impl std::fmt::Debug for BufferPicture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BufferPicture")
            .field("part", &self.part)
            .field("size", &self.size)
            .finish_non_exhaustive()
    }
}

impl BufferPicture {
    /// All of a buffer. Nobody may write to it any more. Only NV12 with a limited range can be
    /// copied to memory.
    #[must_use]
    pub fn new(buffer: CFRetained<CVPixelBuffer>) -> Self {
        let count = |pixels: usize| u32::try_from(pixels).unwrap_or(0);
        let size = Size::new(
            count(CVPixelBufferGetWidth(&buffer)),
            count(CVPixelBufferGetHeight(&buffer)),
        );
        Self {
            buffer,
            part: Part::all(size),
            size,
        }
    }

    /// The buffer it is in, of which it shows only [`Self::shown`].
    #[must_use]
    pub fn buffer(&self) -> &CVPixelBuffer {
        &self.buffer
    }

    /// The whole buffer as C knows it, a `CVPixelBufferRef`, for who takes one over: it has to
    /// be released once. `None` if this picture shows only a part of it, or in another size.
    #[must_use]
    pub fn hand_out(&self) -> Option<NonNull<c_void>> {
        let whole = Self::new(self.buffer.clone());
        let is_whole = self.part == whole.part && self.size == whole.size;
        is_whole.then(|| CFRetained::into_raw(whole.buffer).cast())
    }

    /// The part of the buffer that becomes this picture, in [`Picture::size`].
    #[must_use]
    pub const fn shown(&self) -> Part {
        self.part
    }

    /// Whether its colours are made as in BT.709. Cameras do as they like.
    fn is_bt709(&self) -> bool {
        // SAFETY: the names are constants, and nothing is wanted where the mode would go.
        unsafe {
            let matrix = self
                .buffer
                .attachment(kCVImageBufferYCbCrMatrixKey, std::ptr::null_mut());
            matrix.is_some_and(|matrix| {
                matrix.downcast_ref::<CFString>() == Some(kCVImageBufferYCbCrMatrix_ITU_R_709_2)
            })
        }
    }

    /// Copies the part as large as it is in the buffer.
    fn copy_to(&self, planes: &mut PlanesMut<'_>) -> Result<(), Unreadable> {
        let locked = Locked::new(&self.buffer)?;
        separate(locked.part(self.part)?, planes, self.part.size);
        if self.is_bt709() {
            matrix::TO_BT601.change(planes, self.part.size);
        }
        Ok(())
    }
}

impl Picture for BufferPicture {
    fn size(&self) -> Size {
        self.size
    }

    fn write_to(&self, mut planes: PlanesMut<'_>) -> Result<(), Unreadable> {
        if self.part.size == self.size {
            return self.copy_to(&mut planes);
        }

        let mut own = MemoryPicture::new(self.part.size);
        self.copy_to(&mut own.planes_mut())?;
        let from = own.planes().ok_or(Unreadable)?;
        scale(from, Part::all(self.part.size), planes, self.size);
        Ok(())
    }

    fn part(self: Arc<Self>, part: Part, size: Size) -> Arc<dyn Picture> {
        if part == Part::all(self.size) && size == self.size {
            return self;
        }

        Arc::new(Self {
            buffer: self.buffer.clone(),
            part: self.part.within(self.size, part),
            size,
        })
    }

    fn as_any(self: Arc<Self>) -> Arc<dyn Any + Send + Sync> {
        self
    }
}

/// A buffer whose memory can be read.
struct Locked<'a>(&'a CVPixelBuffer);

impl<'a> Locked<'a> {
    fn new(buffer: &'a CVPixelBuffer) -> Result<Self, Unreadable> {
        if CVPixelBufferGetPixelFormatType(buffer) != FORMAT {
            return Err(Unreadable);
        }
        // SAFETY: it is unlocked in the same way when this is dropped.
        let result =
            unsafe { CVPixelBufferLockBaseAddress(buffer, CVPixelBufferLockFlags::ReadOnly) };
        if result == kCVReturnSuccess {
            Ok(Self(buffer))
        } else {
            tracing::debug!(result, "a picture cannot be locked");
            Err(Unreadable)
        }
    }

    /// The bytes of a plane, and how many there are from one line to the next.
    fn plane(&self, index: usize) -> Result<(&[u8], usize), Unreadable> {
        let stride = CVPixelBufferGetBytesPerRowOfPlane(self.0, index);
        let length = stride * CVPixelBufferGetHeightOfPlane(self.0, index);
        let bytes = CVPixelBufferGetBaseAddressOfPlane(self.0, index).cast::<u8>();
        if bytes.is_null() || length == 0 {
            return Err(Unreadable);
        }
        // SAFETY: a plane has so many lines of so many bytes, nobody writes to them, and they
        // stay where they are until this is dropped.
        Ok((unsafe { slice::from_raw_parts(bytes, length) }, stride))
    }

    /// The planes from the first pixel of a part on.
    fn part(&self, part: Part) -> Result<Joined<'_>, Unreadable> {
        let ((y, y_stride), (uv, uv_stride)) = (self.plane(0)?, self.plane(1)?);
        let (left, top) = (part.x as usize, part.y as usize);
        let of = |plane, start| <[u8]>::get(plane, start..).ok_or(Unreadable);
        Ok(Joined {
            y: of(y, top * y_stride + left)?,
            uv: of(uv, top / 2 * uv_stride + left / 2 * 2)?,
            y_stride,
            uv_stride,
        })
    }
}

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        // SAFETY: it was locked in this way. There is nothing to do if it fails.
        unsafe { CVPixelBufferUnlockBaseAddress(self.0, CVPixelBufferLockFlags::ReadOnly) };
    }
}

#[cfg(test)]
mod tests {
    use std::ptr;

    use objc2_core_video::{CVAttachmentMode, CVPixelBufferCreate};

    use super::*;

    /// A buffer whose left half is dark and whose right half is bright, in one colour.
    fn halves(format: u32) -> CFRetained<CVPixelBuffer> {
        let mut made = ptr::null_mut();
        // SAFETY: the place for it lives until the call returns, and what comes is ours.
        let buffer = unsafe {
            CVPixelBufferCreate(None, 8, 4, format, None, NonNull::from(&mut made));
            CFRetained::from_raw(NonNull::new(made).unwrap())
        };
        // SAFETY: nobody else has it, and all that is written is inside the planes.
        unsafe {
            CVPixelBufferLockBaseAddress(&buffer, CVPixelBufferLockFlags::empty());
            for plane in 0..2 {
                let stride = CVPixelBufferGetBytesPerRowOfPlane(&buffer, plane);
                let first = CVPixelBufferGetBaseAddressOfPlane(&buffer, plane).cast::<u8>();
                for line in 0..CVPixelBufferGetHeightOfPlane(&buffer, plane) {
                    for column in 0..8 {
                        let value = match (plane, column) {
                            (0, 0..4) => 50,
                            (0, _) => 200,
                            (_, column) if column % 2 == 0 => 90,
                            _ => 160,
                        };
                        first.add(line * stride + column).write(value);
                    }
                }
            }
            CVPixelBufferUnlockBaseAddress(&buffer, CVPixelBufferLockFlags::empty());
        }
        buffer
    }

    fn planes(picture: &dyn Picture) -> [Vec<u8>; 3] {
        let copy = MemoryPicture::copy_of(picture).unwrap();
        let planes = copy.planes().unwrap();
        [planes.y.into(), planes.u.into(), planes.v.into()]
    }

    #[test]
    fn a_buffer_is_copied_with_its_colours_apart() {
        let picture = BufferPicture::new(halves(FORMAT));
        assert_eq!(picture.size(), Size::new(8, 4));

        let [y, u, v] = planes(&picture);
        assert_eq!(y[..8], [50, 50, 50, 50, 200, 200, 200, 200]);
        assert_eq!((u, v), (vec![90; 8], vec![160; 8]));
    }

    #[test]
    fn a_part_shows_only_its_pixels() {
        let part = Part {
            x: 4,
            y: 0,
            size: Size::new(4, 4),
        };
        let right = Arc::new(BufferPicture::new(halves(FORMAT))).part(part, Size::new(2, 2));

        assert_eq!(right.size(), Size::new(2, 2));
        assert_eq!(planes(&*right)[0], [200; 4]);
    }

    #[test]
    fn only_a_whole_buffer_is_handed_out() {
        let picture = Arc::new(BufferPicture::new(halves(FORMAT)));
        let handed = picture.hand_out().unwrap();
        // SAFETY: it is a buffer that is ours to release.
        let handed = unsafe { CFRetained::from_raw(handed.cast::<CVPixelBuffer>()) };
        assert!(ptr::eq(&raw const *handed, picture.buffer()));

        let smaller = picture.part(Part::all(Size::new(8, 4)), Size::new(4, 2));
        let smaller = smaller.as_any().downcast::<BufferPicture>().unwrap();
        assert!(smaller.hand_out().is_none());
    }

    #[test]
    fn colours_of_high_definition_become_those_of_memory() {
        let buffer = halves(FORMAT);
        // SAFETY: the name and the value belong together.
        unsafe {
            buffer.set_attachment(
                kCVImageBufferYCbCrMatrixKey,
                kCVImageBufferYCbCrMatrix_ITU_R_709_2,
                CVAttachmentMode::ShouldPropagate,
            );
        }

        let [_, u, v] = planes(&BufferPicture::new(buffer));
        assert_eq!((u[0], v[0]), matrix_of(90, 160));
    }

    fn matrix_of(u: u8, v: u8) -> (u8, u8) {
        let (u, v, _) = matrix::TO_BT601.colour(u, v);
        (u, v)
    }

    #[test]
    fn pixels_of_another_kind_are_not_readable() {
        /// 'BGRA'.
        const OTHER: u32 = 0x4247_5241;

        let mut made = ptr::null_mut();
        // SAFETY: as above.
        let buffer = unsafe {
            CVPixelBufferCreate(None, 8, 4, OTHER, None, NonNull::from(&mut made));
            CFRetained::from_raw(NonNull::new(made).unwrap())
        };
        assert!(MemoryPicture::copy_of(&BufferPicture::new(buffer)).is_err());
    }
}
