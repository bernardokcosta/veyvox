//! Pictures people upload, for the server that takes them and the clients that send them.
//!
//! None of it can be trusted: what a file is, is read from its content and not from
//! its name, and nothing is unpacked that would take more than [`MAX_MEMORY`].

mod cut;
mod photo;
mod webp;

use std::{
    fs::{self, File},
    io::{BufRead, BufReader, BufWriter, Cursor, Seek},
    path::Path,
};

use image::{
    AnimationDecoder, DynamicImage, Frame, Frames, ImageDecoder, ImageError, ImageFormat,
    ImageReader, ImageResult, Limits,
    codecs::{gif, png::PngDecoder, webp::WebPDecoder},
    error::{LimitError, LimitErrorKind, UnsupportedError, UnsupportedErrorKind},
    imageops::{self, FilterType},
    metadata::{LoopCount, Orientation},
};

pub use self::{
    cut::{Area, cut},
    photo::{HEAVY, Photo, lighter},
};

/// The most memory one picture may take, unpacked. A small file can hold a huge one.
const MAX_MEMORY: u64 = 256 * 1024 * 1024;
/// As wide as a picture is shown in a conversation.
const THUMBNAIL_WIDTH: u32 = 800;
/// How exact pictures we write are, up to 100.
const QUALITY: u8 = 80;

/// What a file with a picture in it says about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    /// What it is, whatever its name says.
    pub format: ImageFormat,
    /// How wide it appears. Cameras store how they were held beside the pixels, so a
    /// photo can be stored lying down.
    pub width: u32,
    /// How high it appears.
    pub height: u32,
    /// How to turn the stored pixels.
    pub orientation: Orientation,
}

/// A picture that is open but not unpacked.
struct Unread<'a> {
    look: Look,
    decoder: Box<dyn ImageDecoder + 'a>,
}

impl<'a> Unread<'a> {
    fn new(source: impl BufRead + Seek + 'a) -> ImageResult<Self> {
        let mut limits = Limits::default();
        limits.max_alloc = Some(MAX_MEMORY);
        let mut reader = ImageReader::new(source).with_guessed_format()?;
        reader.limits(limits);
        let format = reader.format().ok_or_else(unknown)?;

        let mut decoder: Box<dyn ImageDecoder + 'a> = Box::new(reader.into_decoder()?);
        let orientation = decoder.orientation()?;
        let (width, height) = match (orientation, decoder.dimensions()) {
            (
                Orientation::Rotate90
                | Orientation::Rotate270
                | Orientation::Rotate90FlipH
                | Orientation::Rotate270FlipH,
                (width, height),
            ) => (height, width),
            (_, size) => size,
        };

        Ok(Self {
            look: Look {
                format,
                width,
                height,
                orientation,
            },
            decoder,
        })
    }

    /// The picture, upright, and its colour profile.
    fn read(mut self) -> ImageResult<(DynamicImage, Option<Vec<u8>>)> {
        if self.decoder.total_bytes() > MAX_MEMORY {
            return Err(too_large());
        }

        let profile = self.decoder.icc_profile().unwrap_or_default();
        let mut picture = DynamicImage::from_decoder(self.decoder)?;
        picture.apply_orientation(self.look.orientation);
        Ok((picture, profile))
    }
}

/// What the file says about its picture. It is not unpacked.
///
/// # Errors
///
/// Fails if it is none.
pub fn look(source: impl BufRead + Seek) -> ImageResult<Look> {
    Unread::new(source).map(|picture| picture.look)
}

/// Whether the picture moves.
fn moves(format: ImageFormat, source: impl BufRead + Seek) -> ImageResult<bool> {
    Ok(match format {
        ImageFormat::Gif => gif::GifDecoder::new(source)?.into_frames().take(2).count() > 1,
        ImageFormat::WebP => WebPDecoder::new(source)?.has_animation(),
        ImageFormat::Png => PngDecoder::new(source)?.is_apng()?,
        _ => false,
    })
}

/// How often a moving picture repeats, and every frame as it appears, one at a time: together they can be
/// a thousand times the file.
fn frames<'a>(
    format: ImageFormat,
    source: impl BufRead + Seek + 'a,
) -> ImageResult<(LoopCount, Frames<'a>)> {
    let check = |(width, height): (u32, u32)| {
        let bytes = u64::from(width) * u64::from(height) * 4;
        if bytes > MAX_MEMORY {
            Err(too_large())
        } else {
            Ok(())
        }
    };

    match format {
        ImageFormat::Gif => {
            let decoder = gif::GifDecoder::new(source)?;
            check(decoder.dimensions())?;
            Ok((decoder.loop_count(), decoder.into_frames()))
        }
        ImageFormat::WebP => {
            let decoder = WebPDecoder::new(source)?;
            check(decoder.dimensions())?;
            Ok((decoder.loop_count(), decoder.into_frames()))
        }
        _ => Err(unknown()),
    }
}

/// Writes a smaller picture for a conversation to `to`, unless none is needed: what is
/// small enough, or moves, is shown as it is. Returns whether it did.
///
/// # Errors
///
/// Fails if the picture cannot be read or the other one not written.
pub fn write_thumbnail(from: &Path, to: &Path) -> ImageResult<bool> {
    let picture = Unread::new(open(from)?)?;
    if picture.look.width <= THUMBNAIL_WIDTH || moves(picture.look.format, open(from)?)? {
        return Ok(false);
    }

    let (picture, profile) = picture.read()?;
    write_small(&picture, profile, to)?;
    Ok(true)
}

/// Writes a frame of a video as its small picture. Returns how large the frame is.
///
/// # Errors
///
/// Fails if the frame cannot be read or the picture not written.
pub fn write_poster(frame: &[u8], to: &Path) -> ImageResult<(u32, u32)> {
    let (picture, profile) = Unread::new(Cursor::new(frame))?.read()?;
    write_small(&picture, profile, to)?;
    Ok((picture.width(), picture.height()))
}

fn write_small(picture: &DynamicImage, profile: Option<Vec<u8>>, to: &Path) -> ImageResult<()> {
    let small = resize(picture, THUMBNAIL_WIDTH);
    fs::write(to, webp::still(&small.into_rgba8(), profile, QUALITY)?)?;
    Ok(())
}

/// How a picture is made to fit a place in the client.
#[derive(Debug, Clone, Copy)]
pub struct Fit {
    /// What it may be.
    pub formats: &'static [ImageFormat],
    /// The longest side it may have.
    pub side: u32,
    /// How exact it is, up to 100.
    pub quality: u8,
    /// Whether it may move. Otherwise only the start of it stays.
    pub may_move: bool,
    /// What the pixels of all frames may add up to, as they came.
    pub max_pixels: u64,
}

/// Why a picture was not made to fit.
#[derive(Debug, thiserror::Error)]
pub enum Unfit {
    /// It would take too long to draw.
    #[error("it has too many pixels")]
    TooManyPixels,
    /// It is broken, or something else.
    #[error(transparent)]
    Unreadable(#[from] ImageError),
}

/// Draws a picture again so that it fits, as WebP. Nothing of the old file stays but
/// what can be seen.
///
/// # Errors
///
/// Fails if it cannot be read, or has more pixels than it may.
pub fn fitted(source: &[u8], fit: Fit) -> Result<Vec<u8>, Unfit> {
    let picture = Unread::new(Cursor::new(source))?;
    let Look {
        format,
        width,
        height,
        ..
    } = picture.look;
    if !fit.formats.contains(&format) {
        return Err(unknown().into());
    }
    let pixels = u64::from(width) * u64::from(height);
    if pixels > fit.max_pixels {
        return Err(Unfit::TooManyPixels);
    }

    let is_moving = fit.may_move
        && matches!(format, ImageFormat::Gif | ImageFormat::WebP)
        && moves(format, Cursor::new(source))?;
    if !is_moving {
        let (picture, profile) = picture.read()?;
        let picture = if width.max(height) > fit.side {
            picture.resize(fit.side, fit.side, FilterType::Lanczos3)
        } else {
            picture
        };
        return Ok(webp::still(&picture.into_rgba8(), profile, fit.quality)?);
    }

    let size = boxed((width, height), fit.side);
    let (loops, frames) = frames(format, Cursor::new(source))?;
    let mut animation = webp::Animation::new(size, loops, fit.quality);
    let mut seen = 0;
    for frame in frames {
        seen += pixels;
        if seen > fit.max_pixels {
            return Err(Unfit::TooManyPixels);
        }

        let frame = frame?;
        let (numerator, denominator) = frame.delay().numer_denom_ms();
        let duration = numerator / denominator.max(1);
        let frame = if size == (width, height) {
            frame.into_buffer()
        } else {
            imageops::resize(frame.buffer(), size.0, size.1, FilterType::Triangle)
        };
        animation.add(frame, duration)?;
    }
    Ok(animation.finish()?)
}

/// How large something is in a box, without getting larger.
fn boxed((width, height): (u32, u32), side: u32) -> (u32, u32) {
    if width >= height {
        (width.min(side), scaled(height, width, side))
    } else {
        (scaled(width, height, side), height.min(side))
    }
}

/// Makes a picture at most `max_width` wide, in its own format and place. What
/// cannot be read, or would stop moving, stays as it is: it is only larger than it
/// has to be.
pub fn shrink(path: &Path, max_width: u32) {
    let smaller = path.with_extension("shrinking");
    let result = write_smaller(path, &smaller, max_width).and_then(|is_smaller| {
        if is_smaller {
            fs::rename(&smaller, path)?;
        }
        Ok(())
    });

    if let Err(error) = result {
        tracing::warn!(%error, file = ?path.file_name(), "a picture stays as large as it is");
        let _ = fs::remove_file(&smaller);
    }
}

/// Whether it had to be written.
fn write_smaller(from: &Path, to: &Path, max_width: u32) -> ImageResult<bool> {
    let picture = Unread::new(open(from)?)?;
    let Look {
        format,
        width,
        height,
        ..
    } = picture.look;
    if width <= max_width {
        return Ok(false);
    }

    if format == ImageFormat::Gif {
        write_smaller_gif(from, to, max_width, scaled(height, width, max_width))?;
    } else if moves(format, open(from)?)? {
        return Ok(false);
    } else {
        let (picture, _) = picture.read()?;
        resize(&picture, max_width).save_with_format(to, format)?;
    }
    Ok(true)
}

fn write_smaller_gif(from: &Path, to: &Path, width: u32, height: u32) -> ImageResult<()> {
    let mut encoder = gif::GifEncoder::new(BufWriter::new(File::create(to)?));
    encoder.set_repeat(gif::Repeat::Infinite)?;

    let (_, frames) = frames(ImageFormat::Gif, open(from)?)?;
    for frame in frames {
        let frame = frame?;
        let delay = frame.delay();
        let smaller = imageops::resize(frame.buffer(), width, height, FilterType::Triangle);
        encoder.encode_frame(Frame::from_parts(smaller, 0, 0, delay))?;
    }
    Ok(())
}

fn resize(picture: &DynamicImage, max_width: u32) -> DynamicImage {
    let height = scaled(picture.height(), picture.width(), max_width);
    picture.resize_exact(max_width.min(picture.width()), height, FilterType::Lanczos3)
}

/// `height` of a picture that gets `max_width` instead of `width` wide.
fn scaled(height: u32, width: u32, max_width: u32) -> u32 {
    let scaled = u64::from(height) * u64::from(max_width.min(width)) / u64::from(width.max(1));
    u32::try_from(scaled).unwrap_or(u32::MAX).max(1)
}

fn open(path: &Path) -> ImageResult<BufReader<File>> {
    Ok(BufReader::new(File::open(path)?))
}

fn too_large() -> ImageError {
    ImageError::Limits(LimitError::from_kind(LimitErrorKind::InsufficientMemory))
}

fn unknown() -> ImageError {
    ImageError::Unsupported(UnsupportedError::from_format_and_kind(
        image::error::ImageFormatHint::Unknown,
        UnsupportedErrorKind::Format(image::error::ImageFormatHint::Unknown),
    ))
}

#[cfg(test)]
mod tests {
    use image::{Delay, Rgba, RgbaImage};
    use tempfile::TempDir;

    use super::*;

    fn size(path: &Path) -> (u32, u32) {
        ImageReader::open(path)
            .unwrap()
            .with_guessed_format()
            .unwrap()
            .into_dimensions()
            .unwrap()
    }

    #[test]
    fn a_wide_picture_gets_smaller_and_a_small_one_stays() {
        let directory = TempDir::new().unwrap();
        for (format, name) in [
            (ImageFormat::Png, "a.png"),
            (ImageFormat::Jpeg, "a.jpg"),
            (ImageFormat::WebP, "a.webp"),
        ] {
            let path = directory.path().join(name);
            DynamicImage::new_rgb8(400, 200)
                .save_with_format(&path, format)
                .unwrap();

            shrink(&path, 500);
            assert_eq!(size(&path), (400, 200));
            shrink(&path, 100);
            assert_eq!(size(&path), (100, 50));
        }
    }

    #[test]
    fn an_animation_keeps_its_frames() {
        let directory = TempDir::new().unwrap();
        let path = directory.path().join("a.gif");
        let frames = (0..3).map(|_| {
            Frame::from_parts(
                RgbaImage::new(40, 20),
                0,
                0,
                Delay::from_numer_denom_ms(100, 1),
            )
        });
        gif::GifEncoder::new(File::create(&path).unwrap())
            .encode_frames(frames)
            .unwrap();

        shrink(&path, 10);

        let frames = gif::GifDecoder::new(open(&path).unwrap())
            .unwrap()
            .into_frames();
        assert_eq!((size(&path), frames.count()), ((10, 5), 3));
    }

    fn moving(size: (u32, u32), frames: u8) -> Vec<u8> {
        let mut file = Vec::new();
        let frames = (0..frames).map(|shade| {
            let picture = RgbaImage::from_pixel(size.0, size.1, Rgba([shade * 20, 0, 0, 255]));
            Frame::from_parts(picture, 0, 0, Delay::from_numer_denom_ms(100, 1))
        });
        gif::GifEncoder::new(&mut file)
            .encode_frames(frames)
            .unwrap();
        file
    }

    const FIT: Fit = Fit {
        formats: &[ImageFormat::Gif, ImageFormat::Png],
        side: 20,
        quality: 80,
        may_move: true,
        max_pixels: 10_000,
    };

    #[test]
    fn a_picture_is_drawn_again_to_fit() {
        for (size, expected) in [((40, 20), (20, 10)), ((10, 40), (5, 20)), ((8, 9), (8, 9))] {
            let mut file = Cursor::new(Vec::new());
            DynamicImage::new_rgb8(size.0, size.1)
                .write_to(&mut file, ImageFormat::Png)
                .unwrap();

            let fitted = fitted(file.get_ref(), FIT).unwrap();

            let look = look(Cursor::new(fitted)).unwrap();
            assert_eq!(look.format, ImageFormat::WebP);
            assert_eq!((look.width, look.height), expected);
        }
    }

    #[test]
    fn a_moving_picture_goes_on_moving_if_it_may() {
        let file = moving((40, 20), 3);
        let count = |fit| {
            let fitted = fitted(&file, fit).unwrap();
            if !moves(ImageFormat::WebP, Cursor::new(&fitted)).unwrap() {
                return 1;
            }
            frames(ImageFormat::WebP, Cursor::new(&fitted))
                .unwrap()
                .1
                .count()
        };

        assert_eq!(count(FIT), 3);
        assert_eq!(
            count(Fit {
                may_move: false,
                ..FIT
            }),
            1
        );
    }

    #[test]
    fn the_pixels_of_all_frames_count() {
        let refused = |file: &[u8]| matches!(fitted(file, FIT), Err(Unfit::TooManyPixels));

        assert!(!refused(&moving((50, 50), 4)));
        assert!(refused(&moving((50, 50), 5)));
        assert!(refused(&moving((101, 100), 1)));
    }

    #[test]
    fn what_is_no_picture_or_breaks_off_is_not_drawn() {
        let file = moving((40, 20), 3);

        assert!(matches!(
            fitted(b"no picture", FIT),
            Err(Unfit::Unreadable(_))
        ));
        assert!(fitted(&file[..file.len() / 2], FIT).is_err());
    }

    #[test]
    fn what_is_no_picture_stays() {
        let directory = TempDir::new().unwrap();
        let path = directory.path().join("a.png");
        fs::write(&path, "no picture").unwrap();

        shrink(&path, 10);

        assert_eq!(fs::read(&path).unwrap(), b"no picture");
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
    }
}
