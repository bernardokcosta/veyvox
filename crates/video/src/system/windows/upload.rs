//! Brings pictures from the memory of the computer to the card.

use std::slice;

use windows::{
    Win32::{
        Foundation::E_FAIL,
        Graphics::{
            Direct3D11::{
                D3D11_BIND_FLAG, D3D11_BIND_RENDER_TARGET, D3D11_CPU_ACCESS_WRITE, D3D11_MAP_WRITE,
                D3D11_MAPPED_SUBRESOURCE, D3D11_USAGE_STAGING, ID3D11Texture2D,
            },
            Dxgi::Common::DXGI_FORMAT_NV12,
        },
    },
    core::Result,
};

use super::{
    card::{About, Card},
    surface::{Colours, Surface},
};
use crate::{MemoryPicture, Picture, Planes, Size};

/// Uploads pictures of one size.
pub(super) struct Uploader {
    size: Size,
    writable: ID3D11Texture2D,
    uploaded: Surface,
}

impl Uploader {
    pub(super) fn new(card: &Card, size: Size) -> Result<Self> {
        // The format has no odd sides.
        let even = Size::new(
            size.width.next_multiple_of(2),
            size.height.next_multiple_of(2),
        );
        let writable = card.texture(&About {
            usage: D3D11_USAGE_STAGING,
            access: D3D11_CPU_ACCESS_WRITE,
            ..About::new(even, DXGI_FORMAT_NV12, D3D11_BIND_FLAG::default())
        })?;
        let texture = card.texture(&About::new(
            even,
            DXGI_FORMAT_NV12,
            D3D11_BIND_RENDER_TARGET,
        ))?;
        Ok(Self {
            size,
            writable,
            uploaded: Surface {
                texture,
                slice: 0,
                colours: Colours::Bt601,
                size: even,
            },
        })
    }

    pub(super) fn is_for(&self, size: Size) -> bool {
        self.size == size
    }

    /// The picture on the card, until the next one is uploaded.
    pub(super) fn upload(&self, card: &Card, picture: &dyn Picture) -> Result<Surface> {
        let copy;
        let planes = if let Some(planes) = picture.planes() {
            planes
        } else {
            copy = MemoryPicture::copy_of(picture).map_err(|_| E_FAIL)?;
            copy.planes().ok_or(E_FAIL)?
        };

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        let size = self.uploaded.size;
        // SAFETY: a mapped texture of this format has its lines of brightness and then half as
        // many of colour, all with the same pitch, until it is unmapped. Nothing refers to
        // them afterwards.
        unsafe {
            card.context
                .Map(&self.writable, 0, D3D11_MAP_WRITE, 0, Some(&raw mut mapped))?;
            let stride = mapped.RowPitch as usize;
            let lines = size.height as usize;
            let bytes =
                slice::from_raw_parts_mut(mapped.pData.cast::<u8>(), stride * (lines + lines / 2));
            combine(planes, self.size, bytes, stride, lines);
            card.context.Unmap(&self.writable, 0);
            card.context
                .CopyResource(&self.uploaded.texture, &self.writable);
        }
        Ok(self.uploaded.clone())
    }
}

/// Writes brightness, and the two colours one after the other for each pixel.
fn combine(from: Planes<'_>, size: Size, to: &mut [u8], stride: usize, lines: usize) {
    let (width, colours) = (size.width as usize, size.colours());
    let (light, both) = to.split_at_mut(stride * lines);

    let rows = from.y.chunks(from.y_stride).zip(light.chunks_mut(stride));
    for (from, to) in rows.take(size.height as usize) {
        to[..width].copy_from_slice(&from[..width]);
    }

    let rows = from
        .u
        .chunks(from.uv_stride)
        .zip(from.v.chunks(from.uv_stride));
    for ((u, v), to) in rows
        .zip(both.chunks_mut(stride))
        .take(colours.height as usize)
    {
        let pixels = u.iter().zip(v).take(colours.width as usize);
        for ((u, v), pair) in pixels.zip(to.as_chunks_mut::<2>().0) {
            *pair = [*u, *v];
        }
    }
}
