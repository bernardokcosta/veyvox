//! What is known of films and songs in files, whoever reads them: on computers the `FFmpeg`
//! inside libwebrtc, which `veyvox-rtc` has, and on phones the system.

use std::{io, sync::Arc};

use crate::{Picture, Size, Written};

/// Where the bytes of a file come from.
pub trait FileSource: Send {
    /// Reads what is there, at least one byte unless it is the end.
    ///
    /// # Errors
    ///
    /// If nothing can be read any more.
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize>;

    /// How long it is, if that is known. Only then something can be found in it.
    fn length(&self) -> Option<u64>;

    /// Reads on from there.
    fn seek(&mut self, place: u64);
}

/// Nothing in a file can be shown or heard here, or nothing more.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct Unplayable(pub String);

/// What a file says about itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FilmFacts {
    /// How long it is, in microseconds.
    pub length_us: Option<u64>,
    /// How large its pictures are, if it has any.
    pub size: Option<Size>,
    /// Whether there is something to hear.
    pub has_sound: bool,
}

/// A picture of a film.
#[derive(Clone)]
pub struct FilmPicture {
    /// The picture. Its numbers do not mean yet what they usually do.
    pub picture: Arc<dyn Picture>,
    /// What they mean.
    pub written: Written,
    /// Whether they use all that a byte can be.
    pub is_full: bool,
}

/// Something of a film, with the time from its beginning in microseconds.
pub enum FilmPart {
    /// To be shown then.
    Picture(i64, FilmPicture),
    /// To be heard from then on.
    Sound {
        /// When.
        at_us: i64,
        /// Samples a second.
        rate: u32,
        /// How many channels take turns.
        channels: usize,
        /// The samples.
        samples: Vec<f32>,
    },
    /// Nothing could be decoded yet.
    Nothing,
    /// There is nothing more.
    End,
}

/// A file that Android reads, which names a place each time.
#[cfg(any(target_os = "android", test))]
pub(crate) struct Shelf {
    source: Box<dyn FileSource>,
    /// Where the next byte is.
    next: u64,
}

#[cfg(any(target_os = "android", test))]
impl Shelf {
    pub(crate) fn new(source: Box<dyn FileSource>) -> Self {
        Self { source, next: 0 }
    }

    pub(crate) fn length(&self) -> Option<u64> {
        self.source.length()
    }

    /// Reads from this place until `to` is full or the file ends, and says how much it was.
    ///
    /// # Errors
    ///
    /// If it cannot be read, or nobody knows how to get there.
    pub(crate) fn read_at(&mut self, place: u64, to: &mut [u8]) -> io::Result<usize> {
        if place != self.next {
            let length = self.source.length().ok_or(io::ErrorKind::NotSeekable)?;
            if place >= length {
                return Ok(0);
            }
            self.source.seek(place);
            self.next = place;
        }
        let mut read = 0;
        while read < to.len() {
            match self.source.read(&mut to[read..])? {
                0 => break,
                count => {
                    read += count;
                    self.next += count as u64;
                }
            }
        }
        Ok(read)
    }
}

/// Makes numbers between -1 and 1 of what a decoder of Android gives, which says how it
/// writes them with one of `AudioFormat.ENCODING_PCM_…`.
#[cfg(any(target_os = "android", test))]
pub(crate) fn samples(bytes: &[u8], encoding: Option<i32>) -> Option<Vec<f32>> {
    /// What each number of a kind is at most.
    const HALF_BYTE: f32 = 128.0;
    const HALF_16: f32 = 32_768.0;
    const HALF_24: f32 = 8_388_608.0;
    const HALF_32: f32 = 2_147_483_648.0;

    #[expect(
        clippy::cast_precision_loss,
        reason = "nobody hears the last bits of a sample"
    )]
    let samples = match encoding {
        None | Some(2) => {
            let all = bytes.as_chunks().0.iter();
            all.map(|sample| f32::from(i16::from_le_bytes(*sample)) / HALF_16)
                .collect()
        }
        Some(3) => bytes
            .iter()
            .map(|sample| (f32::from(*sample) - HALF_BYTE) / HALF_BYTE)
            .collect(),
        Some(4) => {
            let all = bytes.as_chunks().0.iter();
            all.map(|sample| f32::from_le_bytes(*sample)).collect()
        }
        Some(21) => {
            let all = bytes.as_chunks().0.iter();
            all.map(|&[low, middle, high]| {
                // In the upper bytes, so that the sign is where it has to be.
                (i32::from_le_bytes([0, low, middle, high]) >> 8) as f32 / HALF_24
            })
            .collect()
        }
        Some(22) => {
            let all = bytes.as_chunks().0.iter();
            all.map(|sample| i32::from_le_bytes(*sample) as f32 / HALF_32)
                .collect()
        }
        Some(encoding) => {
            tracing::warn!(
                encoding,
                "a decoder writes sound in a way that nobody knows"
            );
            return None;
        }
    };
    Some(samples)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    /// Gives three bytes at a time.
    struct Slow {
        bytes: Vec<u8>,
        place: usize,
        is_long: bool,
    }

    impl FileSource for Slow {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let left = &self.bytes[self.place..];
            let count = left.len().min(buffer.len()).min(3);
            buffer[..count].copy_from_slice(&left[..count]);
            self.place += count;
            Ok(count)
        }

        fn length(&self) -> Option<u64> {
            (!self.is_long).then_some(self.bytes.len() as u64)
        }

        fn seek(&mut self, place: u64) {
            self.place = usize::try_from(place).unwrap();
        }
    }

    fn shelf(is_long: bool) -> Shelf {
        Shelf::new(Box::new(Slow {
            bytes: (0..10).collect(),
            place: 0,
            is_long,
        }))
    }

    /// Android asks for whole blocks, and what is in a film is often in the last one. An error
    /// there would be one of the whole film.
    #[test]
    fn a_piece_that_goes_beyond_the_end_is_as_long_as_what_is_there() {
        let mut shelf = shelf(false);
        let mut to = [0; 8];
        assert_eq!(shelf.read_at(6, &mut to).unwrap(), 4);
        assert_eq!(to[..4], [6, 7, 8, 9]);
        assert_eq!(shelf.read_at(10, &mut to).unwrap(), 0);
        assert_eq!(shelf.read_at(50, &mut to).unwrap(), 0);
        assert_eq!(shelf.read_at(1, &mut to).unwrap(), 8);
        assert_eq!(to, [1, 2, 3, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn what_has_no_known_end_is_only_read_in_turn() {
        let mut shelf = shelf(true);
        assert_eq!(shelf.length(), None);
        let mut to = [0; 4];
        assert_eq!(shelf.read_at(0, &mut to).unwrap(), 4);
        assert_eq!(shelf.read_at(4, &mut to).unwrap(), 4);
        assert!(shelf.read_at(0, &mut to).is_err());
    }

    #[rstest]
    #[case::usual(None, &[0, 0x80, 0, 0x40], &[-1.0, 0.5])]
    #[case::one_byte(Some(3), &[0, 128, 192], &[-1.0, 0.0, 0.5])]
    #[case::fractions(Some(4), &[0, 0, 0, 0x3F], &[0.5])]
    #[case::three_bytes(Some(21), &[0, 0, 0x80, 0, 0, 0x40], &[-1.0, 0.5])]
    #[case::four_bytes(Some(22), &[0, 0, 0, 0xC0], &[-0.5])]
    #[case::half_a_sample_is_none(None, &[0, 0x40, 1], &[0.5])]
    fn sound_is_the_same_however_it_is_written(
        #[case] encoding: Option<i32>,
        #[case] bytes: &[u8],
        #[case] expected: &[f32],
    ) {
        assert_eq!(samples(bytes, encoding).as_deref(), Some(expected));
    }

    #[test]
    fn what_nobody_knows_is_not_heard() {
        assert_eq!(samples(&[1, 2], Some(9)), None);
    }
}
