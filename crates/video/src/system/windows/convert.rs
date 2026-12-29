//! Changes the size and the colours of pictures, with the part of the card that is for it.

use std::{mem::ManuallyDrop, slice, thread, time::Duration};

use windows::{
    Win32::{
        Foundation::{E_FAIL, RECT},
        Graphics::{
            Direct3D11::{
                D3D11_BIND_FLAG, D3D11_BIND_RENDER_TARGET, D3D11_CPU_ACCESS_READ,
                D3D11_MAP_FLAG_DO_NOT_WAIT, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE,
                D3D11_TEX2D_VPIV, D3D11_TEX2D_VPOV, D3D11_USAGE_STAGING,
                D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE, D3D11_VIDEO_PROCESSOR_CONTENT_DESC,
                D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0,
                D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0,
                D3D11_VIDEO_PROCESSOR_STREAM, D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
                D3D11_VPIV_DIMENSION_TEXTURE2D, D3D11_VPOV_DIMENSION_TEXTURE2D, ID3D11Texture2D,
                ID3D11VideoProcessor, ID3D11VideoProcessorEnumerator,
                ID3D11VideoProcessorInputView, ID3D11VideoProcessorOutputView,
            },
            Dxgi::{
                Common::{
                    DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_COLOR_SPACE_TYPE,
                    DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P601,
                    DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709, DXGI_FORMAT_NV12, DXGI_RATIONAL,
                },
                DXGI_ERROR_WAS_STILL_DRAWING,
            },
        },
    },
    core::{Error, Result},
};

use super::{
    card::{About, Card},
    surface::{CardPicture, Colours, Surface},
};
use crate::{Part, PlanesMut, Size};

const fn colour_space(colours: Colours) -> DXGI_COLOR_SPACE_TYPE {
    match colours {
        Colours::Screen => DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709,
        Colours::Bt601 => DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P601,
        Colours::Bt709 => DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
    }
}

/// Makes pictures of one size ones of another.
pub(super) struct Converter {
    ways: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    from: Size,
    to: Size,
}

/// A texture that pictures are written to.
pub(super) struct Target {
    view: ID3D11VideoProcessorOutputView,
    colours: Colours,
}

impl Converter {
    pub(super) fn new(card: &Card, from: Size, to: Size) -> Result<Self> {
        // Only a hint of how fast it has to be.
        let rate = DXGI_RATIONAL {
            Numerator: 60,
            Denominator: 1,
        };
        let about = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: from.width,
            InputHeight: from.height,
            OutputFrameRate: rate,
            OutputWidth: to.width,
            OutputHeight: to.height,
            Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
        };
        // SAFETY: the description lives until the call returns.
        let (ways, processor) = unsafe {
            let ways = card
                .video
                .CreateVideoProcessorEnumerator(&raw const about)?;
            let processor = card.video.CreateVideoProcessor(&ways, 0)?;
            // Otherwise the driver makes the picture what it believes to be nicer.
            card.converting
                .VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            (ways, processor)
        };
        Ok(Self {
            ways,
            processor,
            from,
            to,
        })
    }

    /// Whether it is for this.
    pub(super) fn is_for(&self, from: Size, to: Size) -> bool {
        self.from == from && self.to == to
    }

    /// Lets a texture be written to.
    pub(super) fn target(
        &self,
        card: &Card,
        texture: &ID3D11Texture2D,
        colours: Colours,
    ) -> Result<Target> {
        let about = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 },
            },
        };
        let mut view = None;
        // SAFETY: the description and the place live until the call returns.
        unsafe {
            card.video.CreateVideoProcessorOutputView(
                texture,
                &self.ways,
                &raw const about,
                Some(&raw mut view),
            )?;
        }
        Ok(Target {
            view: view.ok_or_else(Error::empty)?,
            colours,
        })
    }

    fn source(&self, card: &Card, surface: &Surface) -> Result<ID3D11VideoProcessorInputView> {
        let about = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            FourCC: 0,
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_VPIV {
                    MipSlice: 0,
                    ArraySlice: surface.slice,
                },
            },
        };
        let mut view = None;
        // SAFETY: as in `target`.
        unsafe {
            card.video.CreateVideoProcessorInputView(
                &surface.texture,
                &self.ways,
                &raw const about,
                Some(&raw mut view),
            )?;
        }
        view.ok_or_else(Error::empty)
    }

    /// Writes a part of a picture to a texture, which it fills.
    pub(super) fn convert(
        &self,
        card: &Card,
        surface: &Surface,
        part: Part,
        target: &Target,
    ) -> Result<()> {
        let part = rectangle(part);
        let whole = rectangle(Part::all(self.to));
        let mut streams = [D3D11_VIDEO_PROCESSOR_STREAM {
            Enable: true.into(),
            pInputSurface: ManuallyDrop::new(Some(self.source(card, surface)?)),
            ..Default::default()
        }];

        let (context, processor) = (&card.converting, &self.processor);
        // SAFETY: everything they are given lives until the last of them returns, and nobody
        // else uses the processor.
        let done = unsafe {
            context.VideoProcessorSetStreamSourceRect(processor, 0, true, Some(&raw const part));
            context.VideoProcessorSetStreamDestRect(processor, 0, true, Some(&raw const whole));
            context.VideoProcessorSetOutputTargetRect(processor, true, Some(&raw const whole));
            context.VideoProcessorSetStreamColorSpace1(processor, 0, colour_space(surface.colours));
            context.VideoProcessorSetOutputColorSpace1(processor, colour_space(target.colours));
            context.VideoProcessorBlt(processor, &target.view, 0, &streams)
        };
        for stream in &mut streams {
            // SAFETY: it was put there above and nobody uses it afterwards.
            unsafe { ManuallyDrop::drop(&mut stream.pInputSurface) };
        }
        done
    }
}

fn rectangle(part: Part) -> RECT {
    let side = |value: u32| i32::try_from(value).unwrap_or(i32::MAX);
    RECT {
        left: side(part.x),
        top: side(part.y),
        right: side(part.x + part.size.width),
        bottom: side(part.y + part.size.height),
    }
}

/// Brings pictures from the card to the memory of the computer.
pub(super) struct Reader {
    converter: Converter,
    target: Target,
    written: ID3D11Texture2D,
    readable: ID3D11Texture2D,
}

/// How long to wait before asking again whether the card is done.
const PAUSE: Duration = Duration::from_micros(500);
/// How often to ask. A card that needs longer than this has stopped.
const PATIENCE: u32 = 1000;

impl Reader {
    fn new(card: &Card, from: Size, to: Size) -> Result<Self> {
        let converter = Converter::new(card, from, to)?;
        let written = card.texture(&About::new(to, DXGI_FORMAT_NV12, D3D11_BIND_RENDER_TARGET))?;
        let readable = card.texture(&About {
            usage: D3D11_USAGE_STAGING,
            access: D3D11_CPU_ACCESS_READ,
            ..About::new(to, DXGI_FORMAT_NV12, D3D11_BIND_FLAG::default())
        })?;
        Ok(Self {
            target: converter.target(card, &written, Colours::Bt601)?,
            converter,
            written,
            readable,
        })
    }

    fn read(&self, picture: &CardPicture, mut planes: PlanesMut<'_>, size: Size) -> Result<()> {
        let card = &*picture.card;
        self.converter
            .convert(card, &picture.surface, picture.part, &self.target)?;
        // SAFETY: both textures are of the same size and format.
        unsafe { card.context.CopyResource(&self.readable, &self.written) };

        let mapped = map_when_done(card, &self.readable)?;
        let stride = mapped.RowPitch as usize;
        let lines = self.converter.to.height as usize;
        // SAFETY: a mapped texture of this format has its lines of brightness and then half
        // as many of colour, all with the same pitch, until it is unmapped below.
        let bytes = unsafe {
            slice::from_raw_parts(mapped.pData.cast::<u8>(), stride * (lines + lines / 2))
        };
        separate(bytes, stride, lines, &mut planes, size);
        // SAFETY: it is mapped, and `bytes` is not used any more.
        unsafe { card.context.Unmap(&self.readable, 0) };
        Ok(())
    }
}

/// Waits for what is copied to a texture and reads it, without keeping others from the card.
pub(super) fn map_when_done(
    card: &Card,
    readable: &ID3D11Texture2D,
) -> Result<D3D11_MAPPED_SUBRESOURCE> {
    for _ in 0..PATIENCE {
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: the place lives until the call returns.
        let result = unsafe {
            card.context.Map(
                readable,
                0,
                D3D11_MAP_READ,
                D3D11_MAP_FLAG_DO_NOT_WAIT.0.cast_unsigned(),
                Some(&raw mut mapped),
            )
        };
        match result {
            Ok(()) => return Ok(mapped),
            Err(error) if error.code() == DXGI_ERROR_WAS_STILL_DRAWING => {
                thread::sleep(PAUSE);
            }
            Err(error) => return Err(error),
        }
    }
    Err(E_FAIL.into())
}

/// Writes brightness and the two colours, which alternate, to planes of their own.
pub(super) fn separate(
    bytes: &[u8],
    stride: usize,
    lines: usize,
    to: &mut PlanesMut<'_>,
    size: Size,
) {
    let (width, colours) = (size.width as usize, size.colours());
    let (light, both) = bytes.split_at(stride * lines);

    let rows = light.chunks(stride).zip(to.y.chunks_mut(to.y_stride));
    for (from, to) in rows.take(size.height as usize) {
        to[..width].copy_from_slice(&from[..width]);
    }

    let rows =
        to.u.chunks_mut(to.uv_stride)
            .zip(to.v.chunks_mut(to.uv_stride));
    for (from, (u, v)) in both.chunks(stride).zip(rows).take(colours.height as usize) {
        let pixels = from.as_chunks::<2>().0.iter().take(colours.width as usize);
        for ((pair, u), v) in pixels.zip(u).zip(v) {
            (*u, *v) = (pair[0], pair[1]);
        }
    }
}

impl Card {
    /// Copies a picture to the memory of the computer.
    pub(super) fn read(&self, picture: &CardPicture, planes: PlanesMut<'_>) -> Result<()> {
        let size = crate::Picture::size(picture);
        // The format has no odd sides.
        let even = Size::new(
            size.width.next_multiple_of(2),
            size.height.next_multiple_of(2),
        );
        let from = picture.surface.size;

        let mut place = self.reader.lock();
        let fitting = place.take().filter(|one| one.converter.is_for(from, even));
        let reader = match fitting {
            Some(reader) => reader,
            None => Reader::new(self, from, even)?,
        };
        reader.read(picture, planes, size)?;
        *place = Some(reader);
        Ok(())
    }
}
