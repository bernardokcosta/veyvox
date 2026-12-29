//! Photos on their way to a conversation, made lighter before they leave.

use std::io::Cursor;

use image::{DynamicImage, ImageEncoder as _, ImageFormat, ImageResult, codecs::jpeg::JpegEncoder};

use super::{FilterType, Unread, moves, webp};

/// Lighter ones go as they are: the difference would not be worth it.
pub const HEAVY: usize = 350 * 1024;
/// The longest side a photo keeps.
const SIDE: u32 = 2560;
/// How exact it stays, up to 100.
const QUALITY: u8 = 85;
/// It is only taken if it has at most so many percent of the bytes.
const WORTH_IT: usize = 90;

/// A photo that was drawn again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Photo {
    /// The new file.
    pub file: Vec<u8>,
    /// What such files are called, without a dot.
    pub extension: &'static str,
}

/// Draws a photo again if that makes it much lighter. Where it was taken and other notes of
/// the camera do not stay. `None` if it should go as it is: it moves, is light already, or is
/// no photo.
#[must_use]
pub fn lighter(source: &[u8]) -> Option<Photo> {
    if source.len() < HEAVY {
        return None;
    }
    let photo = drawn(source).ok().flatten()?;
    (photo.file.len() * 100 <= source.len() * WORTH_IT).then_some(photo)
}

fn drawn(source: &[u8]) -> ImageResult<Option<Photo>> {
    let picture = Unread::new(Cursor::new(source))?;
    let format = picture.look.format;
    let is_photo = matches!(
        format,
        ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP
    );
    if !is_photo || moves(format, Cursor::new(source))? {
        return Ok(None);
    }

    let (mut picture, profile) = picture.read()?;
    if picture.width().max(picture.height()) > SIDE {
        picture = picture.resize(SIDE, SIDE, FilterType::Lanczos3);
    }
    if format != ImageFormat::Jpeg {
        let file = webp::still(&picture.into_rgba8(), profile, QUALITY)?;
        let extension = "webp";
        return Ok(Some(Photo { file, extension }));
    }

    let mut file = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut file, QUALITY);
    if let Some(profile) = profile {
        // It would look different without it. Every encoder of JPEG takes one.
        encoder
            .set_icc_profile(profile)
            .map_err(image::ImageError::Unsupported)?;
    }
    DynamicImage::from(picture.into_rgb8()).write_with_encoder(encoder)?;
    let extension = "jpg";
    Ok(Some(Photo { file, extension }))
}

#[cfg(test)]
mod tests {
    use image::{Rgb, RgbImage};
    use rstest::rstest;

    use super::*;
    use crate::look;

    /// A picture that does not get small by itself.
    #[expect(clippy::cast_possible_truncation, reason = "at most 255")]
    fn noise(width: u32, height: u32, format: ImageFormat) -> Vec<u8> {
        let mut state = 7_u32;
        let picture = RgbImage::from_fn(width, height, |x, y| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let [grain, ..] = state.to_be_bytes();
            let shade = (x * 255 / width) as u8;
            Rgb([shade ^ (grain & 31), (y * 255 / height) as u8, grain & 63])
        });
        let mut file = Cursor::new(Vec::new());
        DynamicImage::from(picture)
            .write_to(&mut file, format)
            .unwrap();
        file.into_inner()
    }

    #[rstest]
    #[case(ImageFormat::Png, ImageFormat::WebP, "webp")]
    #[case(ImageFormat::WebP, ImageFormat::WebP, "webp")]
    fn a_heavy_photo_gets_lighter(
        #[case] from: ImageFormat,
        #[case] to: ImageFormat,
        #[case] extension: &str,
    ) {
        let source = noise(1200, 800, from);
        let photo = lighter(&source).unwrap();

        let look = look(Cursor::new(&photo.file)).unwrap();
        assert_eq!((look.format, photo.extension), (to, extension));
        assert_eq!((look.width, look.height), (1200, 800));
        assert!(photo.file.len() * 100 <= source.len() * WORTH_IT);
    }

    #[test]
    fn a_huge_photo_of_a_camera_gets_smaller_and_stays_what_it_is() {
        let source = noise(4000, 3000, ImageFormat::Jpeg);
        let photo = lighter(&source).unwrap();

        let look = look(Cursor::new(&photo.file)).unwrap();
        assert_eq!((look.format, photo.extension), (ImageFormat::Jpeg, "jpg"));
        assert_eq!((look.width, look.height), (SIDE, 1920));
    }

    #[test]
    fn what_is_light_is_left_alone() {
        assert_eq!(lighter(&noise(40, 40, ImageFormat::Png)), None);
    }

    #[test]
    fn what_is_no_photo_is_left_alone() {
        assert_eq!(lighter(&vec![7; HEAVY * 2]), None);
    }
}
