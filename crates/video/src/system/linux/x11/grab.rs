//! Takes pictures out of the X server.

use x11rb::{
    connection::Connection as _,
    protocol::{
        shm::{ConnectionExt as _, Seg},
        xproto::{ConnectionExt as _, Drawable, ImageFormat},
    },
};

use super::{
    Result,
    display::{Area, Display},
};
use crate::{
    pixels::{BYTES, Order, Pixels},
    system::linux::memory::Shared,
};

/// All bits of a pixel.
const ALL: u32 = u32::MAX;

/// Where pictures are put.
#[derive(Default)]
pub(super) struct Grabber {
    /// Memory that the server writes to. Without it, each picture goes through the connection.
    shared: Option<(Shared, Seg)>,
    own: Vec<u8>,
}

/// A picture that was taken.
pub(super) struct Grabbed<'a> {
    pub(super) bytes: &'a mut [u8],
    pub(super) area: Area,
}

impl Grabber {
    /// Takes a part of a window or a pixmap, which has to be all there.
    pub(super) fn grab(
        &mut self,
        display: &Display,
        from: Drawable,
        area: Area,
    ) -> Result<Grabbed<'_>> {
        let Area {
            x,
            y,
            width,
            height,
        } = area;
        let length = usize::from(width) * usize::from(height) * BYTES;
        let format = ImageFormat::Z_PIXMAP;
        let connection = &display.connection;
        if let Some(segment) = self.segment(display, length) {
            let asked = connection.shm_get_image(
                from,
                x,
                y,
                width,
                height,
                ALL,
                format.into(),
                segment,
                0,
            )?;
            asked.reply()?;
        } else {
            let asked = connection.get_image(format, from, x, y, width, height, ALL)?;
            self.own = asked.reply()?.data;
        }

        let bytes = match &mut self.shared {
            Some((shared, _)) => &mut shared.bytes_mut()[..length],
            None => &mut self.own[..],
        };
        Ok(Grabbed { bytes, area })
    }

    /// Memory with room for so much, if the server can use it.
    fn segment(&mut self, display: &Display, length: usize) -> Option<Seg> {
        if !display.can.shared {
            return None;
        }
        let fitting = self.shared.as_ref();
        if let Some((_, segment)) = fitting.filter(|(one, _)| one.bytes().len() >= length) {
            return Some(*segment);
        }

        if let Some((_, old)) = self.shared.take() {
            // Both sides give it back on their own.
            display.connection.shm_detach(old).ok()?.ignore_error();
        }
        let (shared, file) = Shared::new(length)
            .inspect_err(|error| tracing::debug!(%error, "no memory for a screen"))
            .ok()?;
        let segment = display.connection.generate_id().ok()?;
        let attached = display.connection.shm_attach_fd(segment, file, false);
        // A server on another computer cannot have it.
        attached.ok()?.check().ok()?;
        self.shared = Some((shared, segment));
        Some(segment)
    }
}

impl Grabbed<'_> {
    pub(super) fn pixels(&self, order: Order) -> Pixels<'_> {
        Pixels {
            bytes: self.bytes,
            stride: usize::from(self.area.width) * BYTES,
            size: self.area.size(),
            order,
        }
    }
}
