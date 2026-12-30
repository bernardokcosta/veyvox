//! Films and songs in files, read and decoded with what libwebrtc has inside.
//!
//! That is the FFmpeg of Chromium, which knows the containers and codecs that a browser
//! does, and the decoders of libwebrtc for VP8, VP9 and AV1. Everything is decoded on the
//! processor, by the thread that asks and the ones that FFmpeg starts for H.264.

use cxx::UniquePtr;

use crate::impl_thread_safety;

#[cxx::bridge(namespace = "livekit_ffi")]
pub mod ffi {
    /// What is in a file.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub struct MediaInfo {
        /// Negative if nobody knows.
        pub duration_us: i64,
        pub has_pictures: bool,
        pub has_sound: bool,
        /// As it is shown, after it was turned.
        pub width: u32,
        pub height: u32,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum MediaKind {
        /// There is nothing more.
        End,
        /// Something was read of which nothing came out yet.
        Nothing,
        Picture,
        Sound,
    }

    /// How the numbers of a picture become colours.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum MediaMatrix {
        Bt601,
        Bt709,
        Bt2020,
    }

    /// What was decoded.
    #[derive(Debug, Clone, Copy)]
    pub struct MediaPiece {
        pub kind: MediaKind,
        /// When it is to be shown or heard.
        pub at_us: i64,
        /// Of a picture.
        pub matrix: MediaMatrix,
        pub is_full_range: bool,
        /// Of a sound.
        pub rate: u32,
        pub channels: u32,
    }

    unsafe extern "C++" {
        include!("livekit/media_file.h");
        include!("livekit/video_frame_buffer.h");

        type VideoFrameBuffer = crate::video_frame_buffer::ffi::VideoFrameBuffer;
        type MediaFile;

        /// Fails if there is nothing in the file that can be decoded.
        fn open_media_file(
            source: Box<SourceHandle>,
            threads: u32,
        ) -> Result<UniquePtr<MediaFile>>;

        fn info(self: &MediaFile) -> MediaInfo;
        /// Reads on, until something was decoded or not. What is broken is left out.
        fn next(self: Pin<&mut MediaFile>) -> Result<MediaPiece>;
        /// The picture that [`Self::next`] spoke of.
        fn take_picture(self: Pin<&mut MediaFile>) -> UniquePtr<VideoFrameBuffer>;
        /// The sound that [`Self::next`] spoke of, one sample for each channel in turn.
        fn take_sound(self: Pin<&mut MediaFile>, samples: &mut Vec<f32>);
        /// Goes to the last picture before this moment that needs no other.
        fn seek(self: Pin<&mut MediaFile>, at_us: i64) -> Result<()>;
    }

    extern "Rust" {
        type SourceHandle;

        fn read(self: &mut SourceHandle, buffer: &mut [u8]) -> i64;
        fn seek_to(self: &mut SourceHandle, place: u64) -> bool;
        fn place(self: &SourceHandle) -> u64;
        fn length(self: &SourceHandle) -> i64;
    }
}

impl_thread_safety!(ffi::MediaFile, Send);

/// Where the bytes of a file come from.
pub trait Source: Send {
    /// Reads what is there, at least one byte unless it is the end.
    ///
    /// # Errors
    ///
    /// If nothing can be read any more.
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize>;

    /// How long it is, if that is known. Only then something can be found in it.
    fn length(&self) -> Option<u64>;

    /// Reads on from there.
    fn seek(&mut self, place: u64);
}

/// The source of a file, and where in it the next byte is.
pub struct SourceHandle {
    source: Box<dyn Source>,
    place: u64,
}

impl SourceHandle {
    /// Negative if it failed, and nothing at the end.
    fn read(&mut self, buffer: &mut [u8]) -> i64 {
        match self.source.read(buffer) {
            Ok(length) => {
                self.place += length as u64;
                i64::try_from(length).unwrap_or(-1)
            }
            Err(_) => -1,
        }
    }

    fn seek_to(&mut self, place: u64) -> bool {
        if self.source.length().is_none_or(|length| place > length) {
            return false;
        }
        if place != self.place {
            self.source.seek(place);
            self.place = place;
        }
        true
    }

    fn place(&self) -> u64 {
        self.place
    }

    /// Negative if nobody knows.
    fn length(&self) -> i64 {
        self.source.length().and_then(|length| i64::try_from(length).ok()).unwrap_or(-1)
    }
}

/// Opens a file. H.264 is decoded by so many threads.
///
/// # Errors
///
/// If there is nothing in it that can be decoded.
pub fn open(source: Box<dyn Source>, threads: u32) -> Result<UniquePtr<ffi::MediaFile>, cxx::Exception> {
    ffi::open_media_file(Box::new(SourceHandle { source, place: 0 }), threads)
}
