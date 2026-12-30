//! MP4 and the files of `QuickTime`, which are almost the same.
//!
//! All that has to be known is in one part of the file, the index. [`Search`] finds it
//! without reading the rest, for whoever cannot wait for a file.

mod times;

use mp4_atom::{Atom as _, Codec, Elst, Moov, Pasp, Stbl, StszSamples, Trak};

use crate::{Film, Piece, Problem, Track, Turned, sound};

/// How many bytes say what a part of the file is.
pub const HEAD: usize = 16;
/// No index is longer: that would be a film of days.
const LONGEST_INDEX: u64 = 64 * 1024 * 1024;
/// More pieces than any film has that is worth it. A broken file can claim every number.
const MOST_PIECES: usize = 8_000_000;

/// Goes from part to part of a file until it finds the index.
#[derive(Debug, Clone)]
pub struct Search {
    place: u64,
    length: u64,
}

impl Search {
    /// In a file of this length.
    #[must_use]
    pub const fn new(length: u64) -> Self {
        Self { place: 0, length }
    }

    /// From where it needs the next [`HEAD`].
    #[must_use]
    pub const fn place(&self) -> u64 {
        self.place
    }

    /// Looks at what is there. Gives how long the index is if it begins right after it at
    /// [`Search::place`], and else goes on.
    ///
    /// # Errors
    ///
    /// If this is no MP4, or one without an index.
    pub fn look(&mut self, head: &[u8; HEAD]) -> Result<Option<usize>, Problem> {
        let [a, b, c, d, kind @ .., _, _, _, _, _, _, _, _] = *head;
        let long = u64::from_be_bytes(
            head[8..]
                .try_into()
                .map_err(|_| Problem::Unknown("no head"))?,
        );
        let (own, whole) = match u32::from_be_bytes([a, b, c, d]) {
            // It goes to the end.
            0 => (8, self.length - self.place),
            1 => (16, long),
            whole => (8, u64::from(whole)),
        };
        let is_one = kind
            .iter()
            .all(|letter| letter.is_ascii_graphic() || *letter == b' ');
        if whole < own || !is_one {
            return Err(Problem::Unknown("this is no film"));
        }
        if kind == *b"moov" {
            let length = whole - own;
            if length > LONGEST_INDEX {
                return Err(Problem::Unknown("its index is too long"));
            }
            self.place += own;
            return Ok(usize::try_from(length).ok());
        }
        self.place = self.place.saturating_add(whole);
        if self.place.saturating_add(HEAD as u64) > self.length {
            return Err(Problem::Unknown("it has no index"));
        }
        Ok(None)
    }
}

/// What the index of a file says.
///
/// # Errors
///
/// If there are no pictures in it, or it is made in a way that nobody here knows.
pub fn film(mut index: &[u8]) -> Result<Film, Problem> {
    let index = Moov::decode_body(&mut index)?;
    let of = |kind: &[u8; 4]| {
        let mut tracks = index.trak.iter();
        tracks.find(|track| track.mdia.hdlr.handler == kind.into())
    };
    let pictures = of(b"vide").ok_or(Problem::Unknown("it has no pictures"))?;
    let sound = of(b"soun").map(|it| track(it, index.mvhd.timescale));
    let sound = sound.transpose()?;
    if sound
        .as_ref()
        .is_some_and(|sound| !sound::is_known(&sound.codec))
    {
        return Err(Problem::Unknown("its sound is of a kind that few can play"));
    }
    let shape = pasp(&pictures.mdia.minf.stbl.stsd.codecs);
    if shape.is_some_and(|shape| shape.h_spacing != shape.v_spacing) {
        return Err(Problem::Unknown("its pixels are no squares"));
    }
    Ok(Film {
        turned: Turned(pictures.tkhd.matrix.clone()),
        pictures: track(pictures, index.mvhd.timescale)?,
        sound,
        kept: None,
    })
}

fn track(track: &Trak, film_rate: u32) -> Result<Track, Problem> {
    let (about, table) = (&track.mdia.mdhd, &track.mdia.minf.stbl);
    let rate = about.timescale;
    // Changing in the middle is allowed, but no phone or program does it.
    let [codec] = &table.stsd.codecs[..] else {
        return Err(Problem::Unknown("it changes how it is encoded"));
    };
    if rate == 0 || film_rate == 0 {
        return Err(Problem::Unknown("it has no time"));
    }
    let mut pieces = pieces(table)?;
    let edits = track.edts.as_ref().and_then(|it| it.elst.as_ref());
    let later = match edits {
        Some(edits) => later(edits, about.duration, rate, film_rate)?,
        None => 0,
    };
    for piece in &mut pieces {
        piece.at += later;
    }
    Ok(Track {
        codec: Codec::clone(codec),
        rate,
        pieces,
    })
}

fn pasp(codecs: &[Codec]) -> Option<&Pasp> {
    match codecs.first()? {
        Codec::Avc1(it) => it.pasp.as_ref(),
        Codec::Hvc1(it) => it.pasp.as_ref(),
        Codec::Hev1(it) => it.pasp.as_ref(),
        Codec::Av01(it) => it.pasp.as_ref(),
        _ => None,
    }
}

/// How much later than its own times say a track begins, or how much earlier: sound has
/// something before its beginning that nobody should hear.
fn later(edits: &Elst, length: Option<u64>, rate: u32, film_rate: u32) -> Result<i64, Problem> {
    let whole =
        |time: u64| i64::try_from(time).map_err(|_| Problem::Unknown("its times are too long"));
    let own = |time: u64| {
        let time = u128::from(time) * u128::from(rate) / u128::from(film_rate);
        u64::try_from(time).unwrap_or(u64::MAX)
    };
    let mut empty = 0;
    let mut entries = edits.entries.iter().peekable();
    while let Some(entry) = entries.next_if(|entry| entry.media_time.is_none()) {
        empty += whole(own(entry.segment_duration))?;
    }
    let Some(entry) = entries.next() else {
        return Ok(empty);
    };
    let start = entry.media_time.unwrap_or(0);
    let shown = own(entry.segment_duration);
    let there = length.unwrap_or(0).saturating_sub(start);
    // Up to a tenth of a second is how sound ends.
    let is_cut = shown > 0 && shown + u64::from(rate) / 10 < there;
    if entries.next().is_some() || entry.media_rate.integer() != 1 || is_cut {
        return Err(Problem::Unknown("it was cut without writing it anew"));
    }
    Ok(empty - whole(start)?)
}

fn pieces(table: &Stbl) -> Result<Vec<Piece>, Problem> {
    const SHORT: Problem = Problem::Unknown("its index has gaps");
    let (count, size) = match &table.stsz.samples {
        StszSamples::Identical { count, size } => (*count as usize, Some(*size)),
        StszSamples::Different { sizes } => (sizes.len(), None),
    };
    if count == 0 || count > MOST_PIECES {
        return Err(Problem::Unknown("it is in fragments"));
    }
    let size = |number: usize| match &table.stsz.samples {
        StszSamples::Different { sizes } => sizes.get(number).copied(),
        StszSamples::Identical { .. } => size,
    };
    let chunks: Vec<u64> = match (&table.stco, &table.co64) {
        (Some(places), _) => places.entries.iter().map(|&place| place.into()).collect(),
        (None, Some(places)) => places.entries.clone(),
        (None, None) => return Err(SHORT),
    };

    let mut times = times::Times::new(table);
    let mut keys = table
        .stss
        .as_ref()
        .map(|keys| keys.entries.iter().peekable());
    let mut pieces = Vec::with_capacity(count);
    let mut runs = table.stsc.entries.iter().peekable();
    let mut in_chunk = 0;
    for (number, &chunk) in (1_u32..).zip(&chunks) {
        while let Some(run) = runs.next_if(|run| run.first_chunk <= number) {
            in_chunk = run.samples_per_chunk;
        }
        let mut place = chunk;
        for _ in 0..in_chunk {
            if pieces.len() == count {
                break;
            }
            let length = size(pieces.len()).ok_or(SHORT)?;
            let is_key = keys.as_mut().is_none_or(|keys| {
                let own = pieces.len() + 1;
                keys.next_if(|&&key| key as usize == own).is_some()
            });
            pieces.push(Piece {
                place,
                length,
                at: times.next().ok_or(SHORT)?,
                is_key,
            });
            place = place.checked_add(length.into()).ok_or(SHORT)?;
        }
    }
    if pieces.len() == count {
        Ok(pieces)
    } else {
        Err(SHORT)
    }
}
