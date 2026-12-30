//! Pictures as older icons of Windows have them: the pixels from the bottom up, then a bit
//! for each pixel that says whether it is seen.

use std::io::Cursor;

use image::{ImageFormat, Rgba, RgbaImage};

const HEADER: usize = 40;
/// As wide and high as an icon can be.
const LARGEST: usize = 256;

/// Writes a picture as PNG. Nothing if it is broken or packed in a way icons are not.
pub(super) fn to_png(bitmap: &[u8]) -> Option<Vec<u8>> {
    let picture = Bitmap::read(bitmap)?.picture()?;
    let mut png = Cursor::new(Vec::new());
    picture.write_to(&mut png, ImageFormat::Png).ok()?;

    Some(png.into_inner())
}

struct Bitmap<'a> {
    width: usize,
    height: usize,
    /// How many bits a pixel has.
    bits: usize,
    /// Blue, green, red and nothing for each color, if pixels name one of these.
    colors: &'a [u8],
    pixels: &'a [u8],
    /// Pictures whose pixels say how much they are seen can come without.
    hidden: Option<&'a [u8]>,
}

impl<'a> Bitmap<'a> {
    fn read(bytes: &'a [u8]) -> Option<Self> {
        let header = usize::try_from(long(bytes, 0)?)
            .ok()
            .filter(|size| *size >= HEADER)?;
        let width = usize::try_from(long(bytes, 4)?).ok()?;
        // Both parts are counted.
        let height = usize::try_from(long(bytes, 8)?).ok()?;
        let bits = usize::from(short(bytes, 14)?);
        let is_packed = long(bytes, 16)? != 0;
        let is_sensible = (1..=LARGEST).contains(&width)
            && (1..=LARGEST).contains(&(height / 2))
            && height.is_multiple_of(2)
            && matches!(bits, 4 | 8 | 24 | 32);
        if is_packed || !is_sensible {
            return None;
        }

        let height = height / 2;
        let colors = match (bits, usize::try_from(long(bytes, 32)?).ok()?) {
            (24 | 32, _) => 0,
            (_, 0) => 1 << bits,
            (_, count) => count,
        };
        let (_, rest) = bytes.split_at_checked(header)?;
        let (colors, rest) = rest.split_at_checked(colors.checked_mul(4)?)?;
        let (pixels, hidden) = rest.split_at_checked(line(width * bits) * height)?;
        let hidden = hidden.get(..line(width) * height);

        (hidden.is_some() || bits == 32).then_some(Self {
            width,
            height,
            bits,
            colors,
            pixels,
            hidden,
        })
    }

    fn picture(&self) -> Option<RgbaImage> {
        let mut picture = RgbaImage::new(
            u32::try_from(self.width).ok()?,
            u32::try_from(self.height).ok()?,
        );
        for (x, y, pixel) in picture.enumerate_pixels_mut() {
            *pixel = self.pixel(usize::try_from(x).ok()?, usize::try_from(y).ok()?)?;
        }

        // Some old ones have pixels that could say it and do not.
        let says_itself = self.bits == 32 && picture.pixels().any(|pixel| pixel.0[3] != 0);
        if !says_itself && let Some(hidden) = self.hidden {
            for (x, y, pixel) in picture.enumerate_pixels_mut() {
                let at = usize::try_from(x).ok()?;
                let line = self.line_of(hidden, 1, usize::try_from(y).ok()?)?;
                let is_hidden = line.get(at / 8)? >> (7 - at % 8) & 1 == 1;
                pixel.0[3] = if is_hidden { 0 } else { u8::MAX };
            }
        }

        Some(picture)
    }

    fn pixel(&self, x: usize, y: usize) -> Option<Rgba<u8>> {
        let line = self.line_of(self.pixels, self.bits, y)?;
        let color = match self.bits {
            32 => {
                let pixel = line.get(x * 4..x * 4 + 4)?;
                return Some(Rgba([pixel[2], pixel[1], pixel[0], pixel[3]]));
            }
            24 => line.get(x * 3..x * 3 + 3)?,
            _ => {
                let two = *line.get(x * self.bits / 8)?;
                let color = match (self.bits, x % 2) {
                    (8, _) => two,
                    (_, 0) => two >> 4,
                    _ => two & 0x0F,
                };
                let at = usize::from(color) * 4;
                self.colors.get(at..at + 3)?
            }
        };

        Some(Rgba([color[2], color[1], color[0], u8::MAX]))
    }

    fn line_of(&self, part: &'a [u8], bits: usize, y: usize) -> Option<&'a [u8]> {
        let length = line(self.width * bits);
        let from = (self.height - 1 - y) * length;

        part.get(from..from + length)
    }
}

/// The bytes of a line with this many bits. Lines are filled up to four bytes.
const fn line(bits: usize) -> usize {
    bits.div_ceil(32) * 4
}

pub(super) fn short(bytes: &[u8], at: usize) -> Option<u16> {
    let bytes = bytes.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes(bytes.try_into().ok()?))
}

pub(super) fn long(bytes: &[u8], at: usize) -> Option<u32> {
    let bytes = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

#[cfg(test)]
pub(super) mod tests {
    use rstest::rstest;

    use super::*;

    /// A picture of 2x2 with these colors, pixels from the bottom left and hidden bits.
    pub(in crate::icons) fn bitmap(
        bits: u16,
        colors: &[u8],
        pixels: &[u8],
        hidden: &[u8],
    ) -> Vec<u8> {
        let mut bytes = vec![0; HEADER];
        bytes[0] = 40;
        bytes[4] = 2;
        bytes[8] = 4;
        bytes[12] = 1;
        bytes[14..16].copy_from_slice(&bits.to_le_bytes());
        bytes[32] = u8::try_from(colors.len() / 4).expect("few colors");

        [&bytes, colors, pixels, hidden].concat()
    }

    fn pixels(png: &[u8]) -> Vec<[u8; 4]> {
        let picture = image::load_from_memory(png)
            .expect("a picture")
            .into_rgba8();
        picture.pixels().map(|pixel| pixel.0).collect()
    }

    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    const NONE: [u8; 4] = [0, 0, 0, 0];
    const SEEN: [u8; 8] = [0; 8];

    #[test]
    fn a_picture_is_turned_upright_and_keeps_what_is_seen() {
        let lines = [[NONE, NONE], [[0, 0, 255, 255], NONE]].concat().concat();
        let png = to_png(&bitmap(32, &[], &lines, &SEEN)).expect("a picture");

        assert_eq!(pixels(&png), [RED, NONE, NONE, NONE]);
    }

    #[rstest]
    #[case::four_bits(4, &[0, 0, 255, 0, 255, 0, 0, 0], &[0x11, 0, 0, 0, 0x01, 0, 0, 0])]
    #[case::eight_bits(8, &[0, 0, 255, 0, 255, 0, 0, 0], &[1, 1, 0, 0, 0, 1, 0, 0])]
    #[case::every_color(24, &[], &[255, 0, 0, 255, 0, 0, 0, 0, 0, 0, 255, 255, 0, 0, 0, 0])]
    #[case::silent(32, &[], &[255, 0, 0, 0, 255, 0, 0, 0, 0, 0, 255, 0, 255, 0, 0, 0])]
    fn pixels_of_every_size_are_read(
        #[case] bits: u16,
        #[case] colors: &[u8],
        #[case] lines: &[u8],
    ) {
        let seen = to_png(&bitmap(bits, colors, lines, &SEEN)).expect("a picture");
        assert_eq!(pixels(&seen), [RED, BLUE, BLUE, BLUE]);

        // The bits are from the bottom up as well.
        let hidden = [0b0100_0000, 0, 0, 0, 0b1000_0000, 0, 0, 0];
        let partly = to_png(&bitmap(bits, colors, lines, &hidden)).expect("a picture");
        let seen: Vec<_> = pixels(&partly).iter().map(|pixel| pixel[3]).collect();
        assert_eq!(seen, [0, 255, 255, 0]);
    }

    #[test]
    fn a_color_that_is_not_there_makes_it_broken() {
        let colors = [0, 0, 255, 0];
        assert_eq!(to_png(&bitmap(8, &colors, &[1; 8], &SEEN)), None);
    }

    #[rstest]
    #[case::short(vec![0; 10])]
    #[case::no_size([&[40, 0, 0, 0][..], &[0; 36]].concat())]
    #[case::cut_off(bitmap(24, &[], &[0; 16], &[]))]
    fn what_is_no_picture_is_none(#[case] bytes: Vec<u8>) {
        assert_eq!(to_png(&bytes), None);
    }

    #[rstest]
    #[case::wide(4, 4096)]
    #[case::high(8, 4096)]
    #[case::one_part(8, 3)]
    #[case::packed(16, 1)]
    #[case::bits(14, 2)]
    fn what_no_icon_is_like_is_none(#[case] at: usize, #[case] value: u16) {
        let mut bytes = bitmap(32, &[], &[0; 16], &SEEN);
        bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());

        assert_eq!(to_png(&bytes), None);
    }
}
