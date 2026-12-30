//! Takes out of a photo what its sender rarely means to publish: where and when it
//! was taken and with which device.
//!
//! The compressed picture is copied as it is, so no quality is lost. What stays is
//! what decoding needs: the tables, the frame and scan headers, the colour profile
//! and the colour transform. How the camera was held stays in a block of its own,
//! because the pixels are not turned. Everything else goes, with what comes after the
//! end of the picture: gain maps and videos of motion photos have metadata too.

const START: u8 = 0xd8;
const END: u8 = 0xd9;
const SCAN: u8 = 0xda;
const COMMENT: u8 = 0xfe;
const STANDALONE: u8 = 0x01;
const RESTARTS: std::ops::RangeInclusive<u8> = 0xd0..=0xd7;
/// Where applications put what they like.
const APPLICATIONS: std::ops::RangeInclusive<u8> = 0xe0..=0xef;
const JFIF: u8 = 0xe0;
const EXIF: u8 = 0xe1;
const PROFILE: u8 = 0xe2;
const ADOBE: u8 = 0xee;

/// The photo without what gives its sender away. `orientation` is how the camera was
/// held, from 1 to 8 as EXIF counts. `None` if there was nothing to take out, or if
/// this is no whole JPEG.
pub(super) fn without_metadata(input: &[u8], orientation: u8) -> Option<Vec<u8>> {
    let mut reader = Reader {
        input,
        at: input.starts_with(&[0xff, START]).then_some(2)?,
    };
    let mut output = Vec::with_capacity(input.len());
    output.extend([0xff, START]);
    let mut turn = (2..=8)
        .contains(&orientation)
        .then(|| turn_block(orientation));
    let mut is_changed = false;

    loop {
        let (marker, had_filling) = reader.marker()?;
        is_changed |= had_filling;

        if marker == END {
            output.extend([0xff, END]);
            is_changed |= reader.at < input.len();
            return is_changed.then_some(output);
        }
        if marker == STANDALONE || RESTARTS.contains(&marker) {
            output.extend([0xff, marker]);
            continue;
        }

        let segment = reader.segment()?;
        if !is_needed(marker, segment) {
            is_changed = true;
            continue;
        }
        if marker != JFIF
            && let Some(turn) = turn.take()
        {
            output.extend(turn);
        }
        output.extend([0xff, marker]);
        output.extend(segment);

        if marker == SCAN {
            output.extend(reader.scan()?);
        }
    }
}

struct Reader<'a> {
    input: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn byte(&mut self) -> Option<u8> {
        let byte = *self.input.get(self.at)?;
        self.at += 1;
        Some(byte)
    }

    /// The next marker, and whether there was filling before it.
    fn marker(&mut self) -> Option<(u8, bool)> {
        if self.byte()? != 0xff {
            return None;
        }

        let mut had_filling = false;
        loop {
            match self.byte()? {
                0xff => had_filling = true,
                marker => return Some((marker, had_filling)),
            }
        }
    }

    /// The length after a marker and what it counts.
    fn segment(&mut self) -> Option<&'a [u8]> {
        let length = self.input.get(self.at..self.at + 2)?;
        let length = usize::from(u16::from_be_bytes(length.try_into().ok()?));
        let segment = self.input.get(self.at..self.at + length)?;
        self.at += length;
        (length >= 2).then_some(segment)
    }

    /// The compressed picture up to the next marker that is not part of it.
    fn scan(&mut self) -> Option<&'a [u8]> {
        let rest = self.input.get(self.at..)?;
        let end = rest.windows(2).position(|pair| {
            pair[0] == 0xff && !matches!(pair[1], 0 | 0xff) && !RESTARTS.contains(&pair[1])
        })?;
        self.at += end;
        rest.get(..end)
    }
}

/// Whether the picture would look different without this segment.
fn is_needed(marker: u8, segment: &[u8]) -> bool {
    let content = segment.get(2..).unwrap_or_default();

    match marker {
        JFIF => true,
        PROFILE => content.starts_with(b"ICC_PROFILE\0"),
        ADOBE => content.starts_with(b"Adobe"),
        COMMENT => false,
        _ => !APPLICATIONS.contains(&marker),
    }
}

/// An EXIF block that says how to turn the picture and nothing else.
fn turn_block(orientation: u8) -> Vec<u8> {
    let mut block = vec![0xff, EXIF, 0, 34];
    block.extend(b"Exif\0\0MM\0*");
    // The list of tags begins right after this header and has one entry.
    block.extend([0, 0, 0, 8, 0, 1]);
    // Tag 0x0112, a 16-bit number, one of them, its value, and no other list.
    block.extend([
        0x01,
        0x12,
        0,
        3,
        0,
        0,
        0,
        1,
        0,
        orientation,
        0,
        0,
        0,
        0,
        0,
        0,
    ]);
    block
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use image::{DynamicImage, ImageFormat, ImageReader, RgbImage, metadata::Orientation};

    use super::*;

    /// A segment as it is in a file.
    fn segment(marker: u8, content: &[u8]) -> Vec<u8> {
        let length = u16::try_from(content.len() + 2).unwrap().to_be_bytes();
        [&[0xff, marker], &length[..], content].concat()
    }

    fn photo() -> Vec<u8> {
        let pixels = RgbImage::from_fn(48, 32, |x, y| {
            image::Rgb([
                u8::try_from(x * 5).unwrap(),
                u8::try_from(y * 7).unwrap(),
                90,
            ])
        });
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::from(pixels)
            .write_to(&mut bytes, ImageFormat::Jpeg)
            .unwrap();
        bytes.into_inner()
    }

    /// The photo with `segments` right after its start.
    fn photo_with(segments: &[Vec<u8>]) -> Vec<u8> {
        let photo = photo();
        [&photo[..2], &segments.concat(), &photo[2..]].concat()
    }

    fn pixels(photo: &[u8]) -> Vec<u8> {
        ImageReader::with_format(Cursor::new(photo), ImageFormat::Jpeg)
            .decode()
            .unwrap()
            .into_bytes()
    }

    fn contains(bytes: &[u8], part: &[u8]) -> bool {
        bytes.windows(part.len()).any(|window| window == part)
    }

    #[test]
    fn position_device_comments_and_what_follows_the_picture_go() {
        let mut photo = photo_with(&[
            segment(EXIF, b"Exif\0\0GPS 0.0, 0.0"),
            segment(EXIF, b"http://ns.adobe.com/xap/1.0/\0<xmp/>"),
            segment(0xed, b"Photoshop IPTC"),
            segment(COMMENT, b"a comment"),
        ]);
        photo.extend(b"a video of the moment before");

        let clean = without_metadata(&photo, 1).unwrap();

        for removed in ["GPS", "xmp", "IPTC", "comment", "video"] {
            assert!(
                !contains(&clean, removed.as_bytes()),
                "{removed} is still there"
            );
        }
        assert_eq!(pixels(&clean), pixels(&photo));
        assert_eq!(without_metadata(&clean, 1), None);
    }

    #[test]
    fn how_the_camera_was_held_stays() {
        let photo = photo_with(&[segment(EXIF, b"Exif\0\0GPS")]);

        for orientation in 2..=8 {
            let clean = without_metadata(&photo, orientation).unwrap();
            let look = veyvox_images::look(Cursor::new(&clean)).unwrap();

            assert_eq!(look.orientation.to_exif(), orientation);
        }
        let upright = without_metadata(&photo, 1).unwrap();
        assert_eq!(
            veyvox_images::look(Cursor::new(&upright))
                .unwrap()
                .orientation,
            Orientation::NoTransforms
        );
    }

    #[test]
    fn colours_stay_what_they_are() {
        let profile = segment(PROFILE, b"ICC_PROFILE\0\x01\x01profile");
        let transform = segment(ADOBE, b"Adobe\0d\0\0\0\0\0");
        let photo = photo_with(&[
            profile.clone(),
            transform.clone(),
            segment(PROFILE, b"MPF\0pictures"),
            segment(ADOBE, b"another"),
        ]);

        let clean = without_metadata(&photo, 1).unwrap();

        assert!(contains(&clean, &profile) && contains(&clean, &transform));
        assert!(!contains(&clean, b"MPF") && !contains(&clean, b"another"));
    }

    #[test]
    fn filling_between_segments_goes() {
        let photo = photo();
        let filled = [&photo[..2], &[0xff, 0xff], &photo[2..]].concat();

        assert_eq!(without_metadata(&filled, 1).unwrap(), photo);
    }

    #[test]
    fn what_is_no_whole_jpeg_is_left_alone() {
        let photo = photo_with(&[segment(EXIF, b"Exif\0\0GPS")]);

        assert_eq!(without_metadata(&photo[..photo.len() - 2], 1), None);
        assert_eq!(without_metadata(&photo[..20], 1), None);
        assert_eq!(without_metadata(b"\x89PNG", 1), None);
        assert_eq!(
            without_metadata(&[0xff, START, 0xff, EXIF, 0, 1, 0xff, END], 1),
            None
        );
        assert_eq!(without_metadata(&[], 1), None);
    }
}
