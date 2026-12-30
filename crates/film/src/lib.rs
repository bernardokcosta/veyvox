//! Reads what is in the files of films, and writes new ones, without decoding anything.
//!
//! A film that is large is made smaller before it is sent: its pictures are encoded again by
//! whoever can, and its sound is taken over as it is. [`Film`] says where in the file each
//! piece of both is, [`Plan`] what becomes of it, and [`Writer`] makes the new file, which is
//! always an MP4 with H.264, because everybody can play that.
//!
//! What this does not know is no error for anybody: such a film is sent as it is.

mod annex_b;
mod browsers;
mod matroska;
pub mod mp4;
mod plan;
mod sound;
mod writer;

use std::io::{self, Read, Seek, SeekFrom};

pub use mp4_atom::Codec;

pub use self::{
    annex_b::{Colours, Units, Written},
    browsers::Config,
    plan::{HEAVY, LARGEST, Plan},
    writer::Writer,
};

/// A film is left as it is.
#[derive(Debug, thiserror::Error)]
pub enum Problem {
    /// It is made in a way that nobody here knows, or is broken.
    #[error("{0}")]
    Unknown(&'static str),
    /// What is in it does not follow the rules.
    #[error("the file is broken: {0}")]
    Mp4(#[from] mp4_atom::Error),
    /// What is in it does not follow the rules.
    #[error("the file is broken: {0}")]
    Matroska(#[from] matroska_demuxer::DemuxError),
    /// It cannot be read.
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// Something of a film that is decoded in one go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Piece {
    /// Where in the file it is.
    pub place: u64,
    /// How many bytes it has.
    pub length: u32,
    /// When it is seen or heard, in parts of a second as [`Track::rate`] says. What is before
    /// the beginning is only decoded for what comes after it.
    pub at: i64,
    /// Whether it can be decoded without the ones before.
    pub is_key: bool,
}

/// The pictures or the sound of a film.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    /// How it is encoded.
    pub codec: Codec,
    /// The parts of a second that [`Piece::at`] counts.
    pub rate: u32,
    /// All of it, in the order in which it is decoded.
    pub pieces: Vec<Piece>,
}

impl Track {
    /// When a piece is seen or heard, in microseconds.
    #[must_use]
    pub fn at_us(&self, piece: &Piece) -> i64 {
        let at_us = i128::from(piece.at) * 1_000_000 / i128::from(self.rate.max(1));
        i64::try_from(at_us).unwrap_or(i64::MAX)
    }
}

/// How the pictures of a camera have to be turned.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Turned(mp4_atom::Matrix);

/// What is in the file of a film.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Film {
    /// The first pictures it has.
    pub pictures: Track,
    /// How they are turned. Only an MP4 says it.
    pub turned: Turned,
    /// The first sound it has. It is always one that an MP4 can have too.
    pub sound: Option<Track>,
    /// The sound itself, if reading the file is the only way to find it.
    kept: Option<Vec<u8>>,
}

/// Whether a file that begins like this can be a film. Then it is worth reading.
#[must_use]
pub fn may_be_one(head: &[u8]) -> bool {
    const BEGINNINGS: [&[u8]; 6] = [b"ftyp", b"moov", b"mdat", b"wide", b"free", b"skip"];
    let kind = head.get(4..8);
    matroska::is_one(head) || kind.is_some_and(|kind| BEGINNINGS.contains(&kind))
}

impl Film {
    /// The bytes of a piece of its sound, out of the file it was read from.
    ///
    /// # Errors
    ///
    /// If they are not there.
    pub fn sound(&self, piece: &Piece, source: &mut (impl Read + Seek)) -> io::Result<Vec<u8>> {
        let length = piece.length as usize;
        if let Some(kept) = &self.kept {
            let start = usize::try_from(piece.place).unwrap_or(usize::MAX);
            let bytes = kept.get(start..).and_then(|it| it.get(..length));
            return bytes
                .map(<[u8]>::to_vec)
                .ok_or_else(|| io::ErrorKind::UnexpectedEof.into());
        }
        let mut bytes = Vec::new();
        source.seek(SeekFrom::Start(piece.place))?;
        source.take(piece.length.into()).read_to_end(&mut bytes)?;
        if bytes.len() < length {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(bytes)
    }

    /// Looks for it in a file.
    ///
    /// # Errors
    ///
    /// If it is no film, or none that this knows.
    pub fn read(mut source: impl Read + Seek) -> Result<Self, Problem> {
        let mut head = [0; mp4::HEAD];
        source.read_exact(&mut head)?;
        let length = source.seek(SeekFrom::End(0))?;
        if matroska::is_one(&head) {
            source.rewind()?;
            return matroska::read(io::BufReader::new(source));
        }

        let mut search = mp4::Search::new(length);
        loop {
            source.seek(SeekFrom::Start(search.place()))?;
            source.read_exact(&mut head)?;
            if let Some(length) = search.look(&head)? {
                source.seek(SeekFrom::Start(search.place()))?;
                let mut index = vec![0; length];
                source.read_exact(&mut index)?;
                return mp4::film(&index);
            }
        }
    }
}
