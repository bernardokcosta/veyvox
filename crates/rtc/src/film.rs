//! Films and songs in files, read by the `FFmpeg` that is a part of libwebrtc. On Android it
//! has none, and `veyvox-video` lets the phone read them.
//!
//! What is in them was written by anybody, and C and C++ read it: whoever opens one does it
//! in a program that may fail.

use std::io;

use cxx::UniquePtr;
use veyvox_video::{FileSource, FilmFacts, FilmPart, FilmPicture, Size, Unplayable, Written};
use webrtc_sys::media_file::{
    self,
    ffi::{MediaFile, MediaKind, MediaMatrix, MediaPiece},
};

use crate::pictures::picture_in;

fn unplayable(exception: &cxx::Exception) -> Unplayable {
    Unplayable(exception.what().to_owned())
}

/// The bytes, as libwebrtc asks for them.
struct Bytes<Source>(Source);

impl<Source: FileSource> media_file::Source for Bytes<Source> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.read(buffer)
    }

    fn length(&self) -> Option<u64> {
        self.0.length()
    }

    fn seek(&mut self, place: u64) {
        self.0.seek(place);
    }
}

/// A film or a song that is read. All of it happens on the thread that asks.
pub struct FilmFile(UniquePtr<MediaFile>);

impl FilmFile {
    /// Opens it, and reads until it is clear what is in it. Pictures may use so many threads.
    ///
    /// # Errors
    ///
    /// If it is neither film nor song, or made in a way that only few can read.
    pub fn open(source: impl FileSource + 'static, threads: u32) -> Result<Self, Unplayable> {
        let opened = media_file::open(Box::new(Bytes(source)), threads);
        opened.map(Self).map_err(|error| unplayable(&error))
    }

    /// What it says about itself.
    #[must_use]
    pub fn facts(&self) -> FilmFacts {
        let info = self.0.info();
        FilmFacts {
            length_us: u64::try_from(info.duration_us).ok(),
            size: info
                .has_pictures
                .then_some(Size::new(info.width, info.height)),
            has_sound: info.has_sound,
        }
    }

    /// Reads on. What is broken is left out.
    ///
    /// # Errors
    ///
    /// If there is no memory for it.
    pub fn read_on(&mut self) -> Result<FilmPart, Unplayable> {
        let piece = self.0.pin_mut().next();
        let piece = piece.map_err(|error| unplayable(&error))?;
        Ok(match piece.kind {
            MediaKind::Picture => match self.picture(piece) {
                Some(picture) => FilmPart::Picture(piece.at_us, picture),
                None => FilmPart::Nothing,
            },
            MediaKind::Sound => {
                let mut samples = Vec::new();
                self.0.pin_mut().take_sound(&mut samples);
                FilmPart::Sound {
                    at_us: piece.at_us,
                    rate: piece.rate,
                    channels: piece.channels as usize,
                    samples,
                }
            }
            MediaKind::End => FilmPart::End,
            _ => FilmPart::Nothing,
        })
    }

    fn picture(&mut self, piece: MediaPiece) -> Option<FilmPicture> {
        let buffer = self.0.pin_mut().take_picture();
        Some(FilmPicture {
            picture: picture_in(buffer.as_ref()?)?,
            written: match piece.matrix {
                MediaMatrix::Bt709 => Written::Bt709,
                MediaMatrix::Bt2020 => Written::Bt2020,
                _ => Written::Bt601,
            },
            is_full: piece.is_full_range,
        })
    }

    /// Reads on from the last place before this one that a picture can be had from. What
    /// comes from there on may still be before it.
    ///
    /// # Errors
    ///
    /// If this place cannot be found. Then it goes on as before.
    pub fn seek(&mut self, at_us: i64) -> Result<(), Unplayable> {
        let found = self.0.pin_mut().seek(at_us);
        found.map_err(|error| unplayable(&error))
    }
}
