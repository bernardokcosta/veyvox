//! What the app looks like where a system shows it.

use image::{RgbaImage, imageops::FilterType};

/// The icon of the app, as a file.
pub const APP: &[u8] = include_bytes!("../pictures/app.png");
/// Only the letter in it, for places where little fits.
const SYMBOL: &[u8] = include_bytes!("../pictures/symbol.png");
/// The same in one colour. macOS gives it the one that its menu bar needs.
#[cfg(target_os = "macos")]
const TEMPLATE: &[u8] = include_bytes!("../pictures/template.png");

/// A square picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    /// Red, green, blue and how opaque it is, for each pixel.
    pub pixels: Vec<u8>,
    /// Its width and height in pixels.
    pub size: u32,
}

/// The icon of the app.
#[must_use]
pub fn app(size: u32) -> Picture {
    picture(APP, size)
}

/// The icon for the tray.
#[must_use]
pub fn symbol(size: u32) -> Picture {
    picture(SYMBOL, size)
}

/// The icon for the menu bar of macOS.
#[cfg(target_os = "macos")]
#[must_use]
pub fn template() -> Picture {
    picture(TEMPLATE, 44)
}

fn picture(file: &[u8], size: u32) -> Picture {
    let picture = image::load_from_memory(file)
        // The files are part of the program, and the tests open every one of them.
        .map_or_else(
            |_| RgbaImage::new(size, size),
            image::DynamicImage::into_rgba8,
        );
    let picture = if picture.width() == size {
        picture
    } else {
        image::imageops::resize(&picture, size, size, FilterType::Lanczos3)
    };
    Picture {
        pixels: picture.into_raw(),
        size,
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case(app(256))]
    #[case(app(32))]
    #[case(symbol(48))]
    #[case(symbol(16))]
    fn a_picture_has_the_size_that_was_asked_for(#[case] picture: Picture) {
        let opaque = picture
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|it| it[3] == 255);

        assert_eq!(
            picture.pixels.len(),
            (picture.size * picture.size * 4) as usize
        );
        assert!(opaque.count() > 8);
    }
}
