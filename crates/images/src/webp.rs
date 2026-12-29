//! Writing WebP, which is small and can move.
//!
//! The format: <https://developers.google.com/speed/webp/docs/riff_container>.

use std::borrow::Cow;

use image::{
    ImageError, ImageFormat, ImageResult, Rgb, RgbImage, RgbaImage,
    error::{EncodingError, ParameterError, ParameterErrorKind},
    imageops,
    metadata::LoopCount,
};
use image_webp::{ColorType, EncoderParams, WebPEncoder};

/// The most pixels the format has room for, in each direction.
const MAX_SIDE: u32 = 16_383;
/// The longest a frame can stay, in milliseconds.
const MAX_DURATION: u32 = 0x00ff_ffff;
/// Pictures are stored in squares of this side.
const BLOCK: u32 = 16;
const MOVES: u8 = 1 << 1;
const HAS_ALPHA: u8 = 1 << 4;
const HAS_PROFILE: u8 = 1 << 5;
/// A frame replaces what is under it.
const REPLACES: u8 = 1 << 1;

/// A picture that stands still.
///
/// # Errors
///
/// Fails if it is larger than the format allows.
pub(super) fn still(
    picture: &RgbaImage,
    profile: Option<Vec<u8>>,
    quality: u8,
) -> ImageResult<Vec<u8>> {
    let pixels = Pixels::encode(picture, quality)?;
    let profile = profile.unwrap_or_default();

    let mut flags = 0;
    if pixels.has_holes {
        flags |= HAS_ALPHA;
    }
    if !profile.is_empty() {
        flags |= HAS_PROFILE;
    }

    let mut content = Vec::with_capacity(pixels.chunks.len());
    if flags != 0 {
        put_chunk(&mut content, *b"VP8X", &header(flags, picture.dimensions()));
    }
    if !profile.is_empty() {
        put_chunk(&mut content, *b"ICCP", &profile);
    }
    content.extend(pixels.chunks);
    Ok(file(&content))
}

fn header(flags: u8, (width, height): (u32, u32)) -> Vec<u8> {
    let mut header = vec![flags, 0, 0, 0];
    put_24(&mut header, width.saturating_sub(1));
    put_24(&mut header, height.saturating_sub(1));
    header
}

fn file(content: &[u8]) -> Vec<u8> {
    let mut file = Vec::with_capacity(content.len() + 12);
    put_chunk(&mut file, *b"RIFF", &[b"WEBP", content].concat());
    file
}

/// The chunks that hold a picture, or a frame of one.
struct Pixels {
    chunks: Vec<u8>,
    has_holes: bool,
}

impl Pixels {
    fn encode(picture: &RgbaImage, quality: u8) -> ImageResult<Self> {
        let (width, height) = picture.dimensions();
        if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
            return Err(ImageError::Parameter(ParameterError::from_kind(
                ParameterErrorKind::DimensionMismatch,
            )));
        }

        let mut chunks = Vec::new();
        let has_holes = picture.pixels().any(|pixel| pixel.0[3] < u8::MAX);
        if has_holes {
            put_chunk(&mut chunks, *b"ALPH", &holes(picture)?);
        }
        put_chunk(&mut chunks, *b"VP8 ", &colors(picture, quality)?);
        Ok(Self { chunks, has_holes })
    }
}

/// The colours. The encoder fills the last blocks with green if they are not whole,
/// which can be seen at the edges. So it gets whole ones, and the real size is
/// written after.
fn colors(picture: &RgbaImage, quality: u8) -> ImageResult<Vec<u8>> {
    /// Where the size is: after the kind of the frame and the mark of its start.
    const SIZE: std::ops::Range<usize> = 6..10;
    let (width, height) = picture.dimensions();
    let whole = RgbImage::from_fn(
        width.next_multiple_of(BLOCK),
        height.next_multiple_of(BLOCK),
        |x, y| {
            let [r, g, b, _] = picture.get_pixel(x.min(width - 1), y.min(height - 1)).0;
            Rgb([r, g, b])
        },
    );

    let mut params = EncoderParams::default();
    params.use_lossy = true;
    params.lossy_quality = quality;
    let mut frame = encode(whole.as_raw(), whole.dimensions(), ColorType::Rgb8, params)?;

    let [w0, w1, _, _] = width.to_le_bytes();
    let [h0, h1, _, _] = height.to_le_bytes();
    if let Some(size) = frame.get_mut(SIZE) {
        size.copy_from_slice(&[w0, w1, h0, h1]);
    }
    Ok(frame)
}

/// Where a picture is transparent: a lossless picture without its header.
fn holes(picture: &RgbaImage) -> ImageResult<Vec<u8>> {
    /// A mark and the size, which is known.
    const HEADER: usize = 5;
    const IS_LOSSLESS_PICTURE: u8 = 1;
    let alpha: Vec<u8> = picture.pixels().map(|pixel| pixel.0[3]).collect();
    let frame = encode(
        &alpha,
        picture.dimensions(),
        ColorType::L8,
        EncoderParams::default(),
    )?;

    let mut holes = vec![IS_LOSSLESS_PICTURE];
    holes.extend(frame.get(HEADER..).unwrap_or_default());
    Ok(holes)
}

/// Encodes pixels. Returns only them, without the file around.
fn encode(
    pixels: &[u8],
    (width, height): (u32, u32),
    colors: ColorType,
    params: EncoderParams,
) -> ImageResult<Vec<u8>> {
    /// The headers of the file and of its only chunk.
    const HEADERS: usize = 20;
    let mut file = Vec::new();
    let mut encoder = WebPEncoder::new(&mut file);
    encoder.set_params(params);
    encoder
        .encode(pixels, width, height, colors)
        .map_err(|error| {
            ImageError::Encoding(EncodingError::new(ImageFormat::WebP.into(), error))
        })?;
    Ok(file.split_off(HEADERS.min(file.len())))
}

/// Writes a moving picture frame by frame. Only what changes between two frames is
/// stored.
pub(super) struct Animation {
    size: (u32, u32),
    loops: u16,
    quality: u8,
    chunks: Vec<u8>,
    last: Option<Shown>,
}

/// The last frame. It waits here for how long it is shown.
struct Shown {
    whole: RgbaImage,
    /// What of it is new, with even left and top edges.
    changed: Area,
    duration: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Area {
    left: u32,
    top: u32,
    width: u32,
    height: u32,
}

impl Animation {
    pub(super) fn new(size: (u32, u32), loops: LoopCount, quality: u8) -> Self {
        Self {
            size,
            loops: match loops {
                LoopCount::Infinite => 0,
                LoopCount::Finite(times) => u16::try_from(times.get()).unwrap_or(0),
            },
            quality,
            chunks: Vec::new(),
            last: None,
        }
    }

    /// Adds the next frame, whole, as it appears for `duration` milliseconds.
    pub(super) fn add(&mut self, frame: RgbaImage, duration: u32) -> ImageResult<()> {
        let whole = Area {
            left: 0,
            top: 0,
            width: frame.width(),
            height: frame.height(),
        };
        let changed = self
            .last
            .as_ref()
            .map_or(Some(whole), |last| difference(&last.whole, &frame));
        let Some(changed) = changed else {
            if let Some(last) = &mut self.last {
                last.duration = last.duration.saturating_add(duration);
            }
            return Ok(());
        };

        self.write_last()?;
        self.last = Some(Shown {
            whole: frame,
            changed,
            duration,
        });
        Ok(())
    }

    /// The whole file.
    pub(super) fn finish(mut self) -> ImageResult<Vec<u8>> {
        self.write_last()?;

        // The background is up to whoever shows it.
        let mut animation = vec![0; 4];
        animation.extend(self.loops.to_le_bytes());

        let mut content = Vec::with_capacity(self.chunks.len());
        put_chunk(
            &mut content,
            *b"VP8X",
            &header(MOVES | HAS_ALPHA, self.size),
        );
        put_chunk(&mut content, *b"ANIM", &animation);
        content.append(&mut self.chunks);
        Ok(file(&content))
    }

    fn write_last(&mut self) -> ImageResult<()> {
        let Some(last) = self.last.take() else {
            return Ok(());
        };
        let Area {
            left,
            top,
            width,
            height,
        } = last.changed;
        let part = if (width, height) == last.whole.dimensions() {
            Cow::Borrowed(&last.whole)
        } else {
            Cow::Owned(imageops::crop_imm(&last.whole, left, top, width, height).to_image())
        };
        let pixels = Pixels::encode(&part, self.quality)?;

        let mut frame = Vec::with_capacity(pixels.chunks.len() + 16);
        put_24(&mut frame, left / 2);
        put_24(&mut frame, top / 2);
        put_24(&mut frame, width - 1);
        put_24(&mut frame, height - 1);
        put_24(&mut frame, last.duration.min(MAX_DURATION));
        frame.push(REPLACES);
        frame.extend(pixels.chunks);
        put_chunk(&mut self.chunks, *b"ANMF", &frame);
        Ok(())
    }
}

/// The smallest area with all that differs, or `None` if nothing does. Frames can only
/// start at even places.
fn difference(old: &RgbaImage, new: &RgbaImage) -> Option<Area> {
    let mut edges: Option<(u32, u32, u32, u32)> = None;
    for ((x, y, new), old) in new.enumerate_pixels().zip(old.pixels()) {
        if new != old {
            let (left, top, right, bottom) = edges.unwrap_or((x, y, x, y));
            edges = Some((left.min(x), top.min(y), right.max(x), bottom.max(y)));
        }
    }

    edges.map(|(left, top, right, bottom)| {
        let (left, top) = (left & !1, top & !1);
        Area {
            left,
            top,
            width: right - left + 1,
            height: bottom - top + 1,
        }
    })
}

fn put_chunk(file: &mut Vec<u8>, name: [u8; 4], content: &[u8]) {
    let size = u32::try_from(content.len()).unwrap_or(u32::MAX);
    file.extend(name);
    file.extend(size.to_le_bytes());
    file.extend(content);
    if content.len() % 2 == 1 {
        file.push(0);
    }
}

fn put_24(file: &mut Vec<u8>, number: u32) {
    let [a, b, c, _] = number.to_le_bytes();
    file.extend([a, b, c]);
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use image::{
        AnimationDecoder as _, DynamicImage, ImageDecoder as _, Rgba, codecs::webp::WebPDecoder,
    };

    use super::*;

    const RED: Rgba<u8> = Rgba([220, 30, 30, 255]);
    const BLUE: Rgba<u8> = Rgba([30, 30, 220, 255]);
    const HOLE: Rgba<u8> = Rgba([0, 0, 0, 0]);

    fn is_like(a: Rgba<u8>, b: Rgba<u8>) -> bool {
        a.0[3] == b.0[3] && (a.0[3] == 0 || a.0.iter().zip(b.0).all(|(a, b)| a.abs_diff(b) < 24))
    }

    #[test]
    fn a_still_picture_looks_the_same_and_keeps_its_holes() {
        for size in [(33, 17), (16, 16), (1, 1), (50, 31)] {
            let expected = |x| if x <= size.0 / 2 { RED } else { HOLE };
            let picture = RgbaImage::from_fn(size.0, size.1, |x, _| expected(x));

            let file = still(&picture, None, 80).unwrap();

            let read = image::load_from_memory_with_format(&file, ImageFormat::WebP)
                .unwrap()
                .to_rgba8();
            assert_eq!(read.dimensions(), size);
            for (x, y, pixel) in read.enumerate_pixels() {
                if x + 3 < size.0 / 2 || expected(x) == HOLE {
                    assert!(is_like(*pixel, expected(x)), "{size:?} {x}, {y}: {pixel:?}");
                }
            }
        }
    }

    #[test]
    fn an_opaque_picture_is_like_itself_up_to_its_edges_and_keeps_its_profile() {
        let picture = RgbaImage::from_pixel(37, 21, BLUE);

        let file = still(&picture, Some(vec![1, 2, 3]), 80).unwrap();

        let mut decoder = WebPDecoder::new(Cursor::new(&file)).unwrap();
        assert_eq!(decoder.icc_profile().unwrap(), Some(vec![1, 2, 3]));
        let read = DynamicImage::from_decoder(decoder).unwrap();
        assert!(!read.color().has_alpha());
        assert!(read.to_rgba8().pixels().all(|pixel| is_like(*pixel, BLUE)));
    }

    #[test]
    fn a_picture_that_does_not_fit_the_format_is_refused() {
        assert!(still(&RgbaImage::new(1, MAX_SIDE + 1), None, 80).is_err());
        assert!(still(&RgbaImage::new(0, 0), None, 80).is_err());
    }

    #[test]
    fn a_moving_picture_shows_every_frame_as_long_as_it_did() {
        let plain = RgbaImage::from_pixel(40, 30, RED);
        let mut changed = plain.clone();
        for x in 21..33 {
            for y in 11..29 {
                changed.put_pixel(x, y, if x < 30 { BLUE } else { HOLE });
            }
        }
        let mut animation = Animation::new((40, 30), LoopCount::Infinite, 80);
        for (frame, duration) in [(&plain, 100), (&plain, 50), (&changed, 70), (&plain, 30)] {
            animation.add(frame.clone(), duration).unwrap();
        }

        let file = animation.finish().unwrap();
        let decoder = WebPDecoder::new(Cursor::new(file)).unwrap();
        assert!(matches!(decoder.loop_count(), LoopCount::Infinite));
        let frames = decoder.into_frames().collect_frames().unwrap();

        let durations: Vec<_> = frames
            .iter()
            .map(|frame| frame.delay().numer_denom_ms().0)
            .collect();
        assert_eq!(durations, [150, 70, 30]);
        for (frame, expected) in frames.iter().zip([&plain, &changed, &plain]) {
            for (x, y) in [(2, 2), (25, 20), (31, 20), (38, 28)] {
                let pixel = *frame.buffer().get_pixel(x, y);
                assert!(
                    is_like(pixel, *expected.get_pixel(x, y)),
                    "{x}, {y}: {pixel:?}"
                );
            }
        }
    }

    #[test]
    fn only_what_changed_is_kept() {
        let old = RgbaImage::new(10, 10);
        let mut new = old.clone();
        new.put_pixel(3, 5, RED);
        new.put_pixel(7, 6, RED);

        let area = Area {
            left: 2,
            top: 4,
            width: 6,
            height: 3,
        };
        assert_eq!(difference(&old, &new), Some(area));
        assert_eq!(difference(&new, &new), None);
    }
}
