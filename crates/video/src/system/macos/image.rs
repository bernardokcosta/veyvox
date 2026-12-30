//! Pictures of the system as bytes of red, green, blue and how solid they are.

use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo, kCGColorSpaceSRGB,
};

use crate::{Image, Size};

const BYTES: usize = 4;
const BITS: usize = 8;

/// Draws a picture as large as this.
pub(super) fn draw(picture: &CGImage, size: Size) -> Option<Image> {
    if size.is_empty() {
        return None;
    }

    let (width, height) = (size.width as usize, size.height as usize);
    let mut rgba = vec![0; width * height * BYTES];
    // SAFETY: the memory has room for so many lines of so many bytes, and lives longer than
    // the context, which is gone after this.
    unsafe {
        let space = CGColorSpace::with_name(Some(kCGColorSpaceSRGB))?;
        let context = CGBitmapContextCreate(
            rgba.as_mut_ptr().cast(),
            width,
            height,
            BITS,
            width * BYTES,
            Some(&space),
            CGImageAlphaInfo::PremultipliedLast.0,
        )?;
        let area = CGRect::new(
            CGPoint::ZERO,
            CGSize::new(f64::from(size.width), f64::from(size.height)),
        );
        CGContext::draw_image(Some(&context), area, Some(picture));
    }
    separate(&mut rgba);
    Some(Image { size, rgba })
}

/// Colours are drawn darker the less solid they are. Makes them what they were.
fn separate(rgba: &mut [u8]) {
    for pixel in rgba.as_chunks_mut::<BYTES>().0 {
        let [colours @ .., solid] = pixel;
        let solid = u16::from(*solid);
        if solid == 0 || solid == u16::from(u8::MAX) {
            continue;
        }
        for colour in colours {
            let whole = (u16::from(*colour) * u16::from(u8::MAX) + solid / 2) / solid;
            *colour = u8::try_from(whole).unwrap_or(u8::MAX);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_do_not_become_darker_where_a_picture_is_less_solid() {
        let mut rgba = [100, 50, 0, 128, 10, 20, 30, 255, 0, 0, 0, 0];
        separate(&mut rgba);

        assert_eq!(rgba, [199, 100, 0, 128, 10, 20, 30, 255, 0, 0, 0, 0]);
    }
}
