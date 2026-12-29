//! A part of a picture that somebody chose, such as for the picture of their account.

use std::io::Cursor;

use image::ImageResult;

use super::{FilterType, Unread, webp};

const QUALITY: u8 = 85;

/// A part of a picture, in its pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    /// How far it is from the left.
    pub x: u32,
    /// How far it is from the top.
    pub y: u32,
    /// How wide it is.
    pub width: u32,
    /// How high it is.
    pub height: u32,
}

/// Cuts out a part of a picture, with no side longer than `most`, as WebP. Of one that moves
/// only the start stays. What is outside of the picture is not part of it.
///
/// # Errors
///
/// Fails if it cannot be read.
pub fn cut(source: &[u8], area: Area, most: Option<u32>) -> ImageResult<Vec<u8>> {
    let (picture, profile) = Unread::new(Cursor::new(source))?.read()?;
    let x = area.x.min(picture.width().saturating_sub(1));
    let y = area.y.min(picture.height().saturating_sub(1));
    let width = area.width.clamp(1, picture.width() - x);
    let height = area.height.clamp(1, picture.height() - y);

    let mut part = picture.crop_imm(x, y, width, height);
    if let Some(most) = most.filter(|most| width.max(height) > *most) {
        part = part.resize(most, most, FilterType::Lanczos3);
    }
    webp::still(&part.into_rgba8(), profile, QUALITY)
}

#[cfg(test)]
mod tests {
    use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};

    use super::*;

    /// Red on the left, blue on the right.
    fn halves() -> Vec<u8> {
        let picture = RgbaImage::from_fn(400, 200, |x, _| {
            if x < 200 {
                Rgba([255, 0, 0, 255])
            } else {
                Rgba([0, 0, 255, 255])
            }
        });
        let mut file = Cursor::new(Vec::new());
        DynamicImage::from(picture)
            .write_to(&mut file, ImageFormat::Png)
            .expect("a picture is written");
        file.into_inner()
    }

    fn cut_out(area: Area, most: Option<u32>) -> RgbaImage {
        let file = cut(&halves(), area, most).expect("a part is cut out");
        image::load_from_memory(&file)
            .expect("the part is a picture")
            .into_rgba8()
    }

    #[test]
    fn only_the_chosen_part_stays() {
        let area = Area {
            x: 250,
            y: 20,
            width: 100,
            height: 80,
        };
        let part = cut_out(area, None);
        assert_eq!(part.dimensions(), (100, 80));
        let Rgba([red, _, blue, _]) = *part.get_pixel(50, 40);
        assert!(red < 20 && blue > 235, "{red} {blue}");
    }

    #[test]
    fn a_large_part_gets_smaller_and_a_small_one_stays() {
        let area = Area {
            x: 0,
            y: 0,
            width: 400,
            height: 200,
        };
        assert_eq!(cut_out(area, Some(100)).dimensions(), (100, 50));
        assert_eq!(cut_out(area, Some(512)).dimensions(), (400, 200));
    }

    #[test]
    fn a_part_ends_where_the_picture_does() {
        let area = Area {
            x: 390,
            y: 190,
            width: 100,
            height: 100,
        };
        assert_eq!(cut_out(area, None).dimensions(), (10, 10));
    }
}
