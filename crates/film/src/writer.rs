//! A new film: an MP4 with everything a player needs to know at its beginning.

use mp4_atom::{
    Co64, Codec, Dinf, Dref, DrefEntry, Edts, Elst, ElstEntry, Encode as _, FourCC, Ftyp, Hdlr,
    Matrix, Mdhd, Mdia, Minf, Moov, Mvhd, Smhd, Stbl, Stco, Stsc, StscEntry, Stsd, Stss, Stsz,
    StszSamples, Stts, SttsEntry, Tkhd, Trak, Url, Vmhd,
};

use crate::{Piece, Problem, Track, Turned};

/// The parts of a second in which times of pictures and of the whole film are written.
const RATE: u32 = 90_000;
/// How long the last picture is seen if it is the only one.
const ONE: u32 = RATE / 30;
/// No language.
const LANGUAGE: &str = "und";

/// What is known of one track while its pieces come.
#[derive(Debug, Clone)]
struct Row {
    rate: u32,
    /// How long a piece lasts of which nobody knows it.
    usual: u32,
    pieces: Vec<Piece>,
    /// How many pieces lie next to each other in the file, and where the first one is.
    chunks: Vec<(u64, u32)>,
}

/// Remembers where in the new file everything is. Whoever uses it keeps the bytes, one after
/// the other in the order in which they were added, and puts [`Writer::head`] before them.
#[derive(Debug, Clone)]
pub struct Writer {
    pictures: Row,
    sound: Option<(Codec, Row)>,
    turned: Turned,
    /// How many bytes there are.
    length: u64,
    /// Whether the last piece was a picture.
    was_picture: Option<bool>,
}

impl Row {
    const fn new(rate: u32, usual: u32) -> Self {
        Self {
            rate,
            usual,
            pieces: Vec::new(),
            chunks: Vec::new(),
        }
    }

    fn add(&mut self, piece: Piece, is_next: bool) {
        match self.chunks.last_mut() {
            Some((_, count)) if is_next => *count += 1,
            _ => self.chunks.push((piece.place, 1)),
        }
        self.pieces.push(piece);
    }

    /// How long each piece lasts: until the next one begins.
    fn lengths(&self) -> impl Iterator<Item = u32> {
        let mut last = self.usual;
        let nexts = self.pieces.iter().skip(1).map(|piece| Some(piece.at));
        self.pieces
            .iter()
            .zip(nexts.chain([None]))
            .map(move |(piece, next)| {
                if let Some(next) = next {
                    last = u32::try_from(next - piece.at).unwrap_or(0);
                }
                last
            })
    }

    fn table(&self, codec: Codec, before: u64, has_keys: bool) -> Stbl {
        let mut lengths: Vec<SttsEntry> = Vec::new();
        for length in self.lengths() {
            match lengths.last_mut() {
                Some(last) if last.sample_delta == length => last.sample_count += 1,
                _ => lengths.push(SttsEntry {
                    sample_count: 1,
                    sample_delta: length,
                }),
            }
        }
        let mut runs: Vec<StscEntry> = Vec::new();
        for (number, &(_, count)) in (1..).zip(&self.chunks) {
            if runs.last().is_none_or(|run| run.samples_per_chunk != count) {
                runs.push(StscEntry {
                    first_chunk: number,
                    samples_per_chunk: count,
                    sample_description_index: 1,
                });
            }
        }
        let keys = (1..).zip(&self.pieces).filter(|(_, piece)| piece.is_key);
        let keys = keys.map(|(number, _)| number).collect();
        let places: Vec<_> = self
            .chunks
            .iter()
            .map(|(place, _)| before + place)
            .collect();
        let short: Result<Vec<_>, _> = places.iter().map(|&place| u32::try_from(place)).collect();
        let (short, long) = match short {
            Ok(entries) => (Some(Stco { entries }), None),
            Err(_) => (None, Some(Co64 { entries: places })),
        };
        Stbl {
            stsd: Stsd {
                codecs: vec![codec],
            },
            stts: Stts { entries: lengths },
            stss: has_keys.then_some(Stss { entries: keys }),
            stsc: Stsc { entries: runs },
            stsz: Stsz {
                samples: StszSamples::Different {
                    sizes: self.pieces.iter().map(|piece| piece.length).collect(),
                },
            },
            stco: short,
            co64: long,
            ..Default::default()
        }
    }

    /// A time of this track as one of the whole film.
    fn of_film(&self, time: u64) -> u64 {
        let time = u128::from(time) * u128::from(RATE) / u128::from(self.rate.max(1));
        u64::try_from(time).unwrap_or(u64::MAX)
    }

    fn track(&self, number: u32, table: Stbl) -> Trak {
        let whole: u64 = self.lengths().map(u64::from).sum();
        let first = self.pieces.first().map_or(0, |piece| piece.at);
        let (empty, skipped) = if first < 0 {
            (0, first.unsigned_abs())
        } else {
            (self.of_film(first.unsigned_abs()), 0)
        };
        let shown = self.of_film(whole.saturating_sub(skipped));
        let mut edits = Vec::new();
        if empty > 0 {
            edits.push(ElstEntry {
                segment_duration: empty,
                media_time: None,
                media_rate: 1.into(),
            });
        }
        edits.push(ElstEntry {
            segment_duration: shown,
            media_time: Some(skipped),
            media_rate: 1.into(),
        });
        Trak {
            tkhd: Tkhd {
                track_id: number,
                duration: Some(empty + shown),
                enabled: true,
                in_movie: true,
                ..Default::default()
            },
            edts: Some(Edts {
                elst: Some(Elst { entries: edits }),
            }),
            mdia: Mdia {
                mdhd: Mdhd {
                    timescale: self.rate,
                    duration: Some(whole),
                    language: LANGUAGE.to_owned(),
                    ..Default::default()
                },
                minf: Minf {
                    dinf: Dinf {
                        dref: Dref {
                            // The bytes are in the same file.
                            entries: vec![DrefEntry::Url(Url::default())],
                        },
                    },
                    stbl: table,
                    ..Default::default()
                },
                ..Default::default()
            },
            ..Default::default()
        }
    }
}

impl Writer {
    /// A film whose pictures are `turned` as those of another one, with its sound if it has
    /// some.
    #[must_use]
    pub fn new(turned: Turned, sound: Option<&Track>) -> Self {
        Self {
            pictures: Row::new(RATE, ONE),
            sound: sound.map(|it| (it.codec.clone(), Row::new(it.rate, 0))),
            turned,
            length: 0,
            was_picture: None,
        }
    }

    /// Adds a picture that is seen from then on, later than the last one.
    pub fn add_picture(&mut self, at_us: i64, length: u32, is_key: bool) {
        let at = i128::from(at_us) * i128::from(RATE) / 1_000_000;
        let piece = Piece {
            place: self.length,
            length,
            at: i64::try_from(at).unwrap_or(i64::MAX),
            is_key,
        };
        self.pictures.add(piece, self.was_picture == Some(true));
        self.added(length, true);
    }

    /// Adds a piece of the sound of the other film.
    pub fn add_sound(&mut self, piece: &Piece) {
        let own = Piece {
            place: self.length,
            ..*piece
        };
        if let Some((_, row)) = &mut self.sound {
            row.add(own, self.was_picture == Some(false));
            self.added(piece.length, false);
        }
    }

    fn added(&mut self, length: u32, is_picture: bool) {
        self.length += u64::from(length);
        self.was_picture = Some(is_picture);
    }

    /// How many bytes were added.
    #[must_use]
    pub const fn length(&self) -> u64 {
        self.length
    }

    /// What comes before those bytes. The pictures are encoded as `codec` says.
    ///
    /// # Errors
    ///
    /// If this codec cannot be in an MP4, or the film is too long for one.
    pub fn head(&self, codec: &Codec) -> Result<Vec<u8>, Problem> {
        // How long it is does not depend on what is in it.
        let length = self.written(codec, 0)?.len() as u64;
        self.written(codec, length)
    }

    fn written(&self, codec: &Codec, before: u64) -> Result<Vec<u8>, Problem> {
        let size = codec.visual().map(|visual| (visual.width, visual.height));
        let (width, height) = size.ok_or(Problem::Unknown("these are no pictures"))?;
        let table = self.pictures.table(codec.clone(), before, true);
        let mut pictures = self.pictures.track(1, table);
        pictures.tkhd.width = width.into();
        pictures.tkhd.height = height.into();
        pictures.tkhd.matrix = Matrix::clone(&self.turned.0);
        pictures.mdia.hdlr = handler(*b"vide");
        pictures.mdia.minf.vmhd = Some(Vmhd::default());

        let mut tracks = vec![pictures];
        if let Some((codec, row)) = &self.sound
            && !row.pieces.is_empty()
        {
            let mut sound = row.track(2, row.table(codec.clone(), before, false));
            sound.tkhd.volume = 1.into();
            sound.tkhd.alternate_group = 1;
            sound.mdia.hdlr = handler(*b"soun");
            sound.mdia.minf.smhd = Some(Smhd::default());
            tracks.push(sound);
        }
        let length = tracks.iter().filter_map(|track| track.tkhd.duration).max();
        let index = Moov {
            mvhd: Mvhd {
                timescale: RATE,
                duration: length,
                rate: 1.into(),
                volume: 1.into(),
                next_track_id: 3,
                ..Default::default()
            },
            trak: tracks,
            ..Default::default()
        };

        let mut head = Vec::new();
        Ftyp {
            major_brand: b"isom".into(),
            minor_version: 512,
            compatible_brands: [b"isom", b"iso2", b"avc1", b"mp41"]
                .map(FourCC::from)
                .into(),
        }
        .encode(&mut head)?;
        index.encode(&mut head)?;
        let whole = u32::try_from(self.length + 8);
        let whole = whole.map_err(|_| Problem::Unknown("it is too long"))?;
        head.extend(whole.to_be_bytes());
        head.extend(b"mdat");
        Ok(head)
    }
}

fn handler(kind: [u8; 4]) -> Hdlr {
    Hdlr {
        handler: FourCC::from(kind),
        ..Default::default()
    }
}
