//! H.264 as it goes over a network, with marks between its units, made into what is in a file,
//! with lengths before them.

use mp4_atom::{Avc1, Avcc, Codec, Colr, Visual};

use crate::Problem;

/// Kinds of units that are said once for the whole film.
const SEQUENCE: u8 = 7;
const PICTURE: u8 = 8;
/// Marks where a picture begins. In a file that is known.
const DELIMITER: u8 = 9;
/// How many bytes a length has.
const LENGTH: u8 = 4;

/// How ITU-T H.273 names the parts of a way to write colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(missing_docs, reason = "the names of the standard")]
pub struct Written {
    pub primaries: u16,
    pub transfer: u16,
    pub matrix: u16,
    pub is_full: bool,
}

impl From<Written> for Colr {
    fn from(written: Written) -> Self {
        Self::Nclx {
            colour_primaries: written.primaries,
            transfer_characteristics: written.transfer,
            matrix_coefficients: written.matrix,
            full_range_flag: written.is_full,
        }
    }
}

/// How the numbers of pictures become colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Colours {
    /// The encoder says it in what it makes.
    Said,
    /// Like this, and nothing else says it.
    Written(Written),
}

impl Colours {
    /// As in BT.601.
    pub const BT601: Self = Self::Written(Written {
        primaries: 6,
        transfer: 6,
        matrix: 6,
        is_full: false,
    });
}

/// Makes pictures of an encoder those of a file, and learns from them how they are encoded.
#[derive(Debug, Clone, Default)]
pub struct Units {
    sequence: Vec<u8>,
    picture: Vec<u8>,
}

impl Units {
    /// A picture as it is in a file.
    ///
    /// # Errors
    ///
    /// If the encoder changes its mind in the middle of a film.
    pub fn filed(&mut self, encoded: &[u8]) -> Result<Vec<u8>, Problem> {
        let mut filed = Vec::with_capacity(encoded.len() + 8);
        for unit in units(encoded) {
            let own = match unit.first().map(|first| first & 0x1f) {
                Some(SEQUENCE) => &mut self.sequence,
                Some(PICTURE) => &mut self.picture,
                None | Some(DELIMITER) => continue,
                Some(_) => {
                    let length = u32::try_from(unit.len());
                    let length = length.map_err(|_| Problem::Unknown("a picture is too large"))?;
                    filed.extend(length.to_be_bytes());
                    filed.extend(unit);
                    continue;
                }
            };
            if own.is_empty() {
                unit.clone_into(own);
            } else if own != unit {
                return Err(Problem::Unknown("the encoder changed its mind"));
            }
        }
        Ok(filed)
    }

    /// How the pictures are encoded, once there was one.
    ///
    /// # Errors
    ///
    /// If the encoder never said it.
    pub fn codec(&self, (width, height): (u32, u32), colours: Colours) -> Result<Codec, Problem> {
        const SMALL: Problem = Problem::Unknown("the pictures are too large");
        Ok(Codec::Avc1(Avc1 {
            visual: Visual {
                data_reference_index: 1,
                width: width.try_into().map_err(|_| SMALL)?,
                height: height.try_into().map_err(|_| SMALL)?,
                ..Default::default()
            },
            avcc: Avcc {
                length_size: LENGTH,
                ..Avcc::new(&self.sequence, &self.picture)?
            },
            btrt: None,
            colr: match colours {
                Colours::Said => Vec::new(),
                Colours::Written(written) => vec![written.into()],
            },
            pasp: None,
            taic: None,
            fiel: None,
            spatial: None,
        }))
    }
}

/// What is between the marks.
fn units(mut encoded: &[u8]) -> impl Iterator<Item = &[u8]> {
    const MARK: [u8; 3] = [0, 0, 1];
    let find = |bytes: &[u8]| bytes.windows(MARK.len()).position(|it| it == MARK);
    encoded = find(encoded).map_or(&[], |at| &encoded[at + MARK.len()..]);
    std::iter::from_fn(move || {
        if encoded.is_empty() {
            return None;
        }
        let (unit, rest) = match find(encoded) {
            Some(end) => (&encoded[..end], &encoded[end + MARK.len()..]),
            None => (encoded, &[][..]),
        };
        encoded = rest;
        // No unit ends with nothing: that belongs to the next mark.
        let end = unit
            .iter()
            .rposition(|byte| *byte != 0)
            .map_or(0, |at| at + 1);
        Some(&unit[..end])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPS: &[u8] = &[0x67, 0x42, 0xe0, 0x1f, 0xda, 0x01, 0x40, 0x16, 0xe4];
    const PPS: &[u8] = &[0x68, 0xce, 0x3c, 0x80];

    fn marked(units: &[&[u8]]) -> Vec<u8> {
        let marks: [&[u8]; 2] = [&[0, 0, 0, 1], &[0, 0, 1]];
        let marks = marks.into_iter().cycle();
        let all = marks.zip(units);
        all.flat_map(|(mark, unit)| [mark, *unit].concat())
            .collect()
    }

    #[test]
    fn a_picture_has_lengths_instead_of_marks() {
        let mut units = Units::default();
        let first = marked(&[&[9, 0xf0], SPS, PPS, &[0x65, 1, 0, 0, 3], &[0x65, 2]]);
        let filed = units.filed(&first).unwrap();

        let expected = [0, 0, 0, 5, 0x65, 1, 0, 0, 3, 0, 0, 0, 2, 0x65, 2];
        assert_eq!(filed, expected);
        let Codec::Avc1(codec) = units.codec((1280, 720), Colours::BT601).unwrap() else {
            panic!("it is H.264")
        };
        assert_eq!(codec.avcc.sequence_parameter_sets, [SPS]);
        assert_eq!(codec.avcc.picture_parameter_sets, [PPS]);
        assert_eq!(codec.avcc.avc_profile_indication, 0x42);
        assert_eq!((codec.visual.width, codec.visual.height), (1280, 720));
    }

    #[test]
    fn the_pictures_of_a_film_are_all_encoded_in_one_way() {
        let mut units = Units::default();
        assert!(units.codec((2, 2), Colours::Said).is_err());
        units.filed(&marked(&[SPS, PPS])).unwrap();
        assert!(units.filed(&marked(&[SPS, &[0x41, 1]])).is_ok());
        assert!(units.filed(&marked(&[&[0x68, 1]])).is_err());
    }

    #[test]
    fn what_has_no_marks_is_no_picture() {
        assert_eq!(Units::default().filed(&[1, 2, 3]).unwrap(), [0_u8; 0]);
    }
}
