//! What encodes and decodes pictures.

use std::sync::Arc;

use crate::{Picture, Size};

/// How a picture is made small.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Profile {
    /// H.264 with the tools that everything reads.
    ConstrainedBaseline,
    /// H.264 that looks the same with fewer bits.
    High,
    /// H.265 with eight bits for each number. It needs the fewest, but not everything reads it.
    Hevc,
}

/// Why a codec does not do what it should.
#[derive(Debug, Clone, thiserror::Error)]
pub enum CodecError {
    /// It cannot do this: another one has to.
    #[error("{0} is not possible here")]
    Unsupported(&'static str),
    /// It worked until now. The graphics card may be gone.
    #[error("the codec failed: {0}")]
    Failed(String),
    /// Nothing can be decoded until another key frame.
    #[error("what is decoded has a gap")]
    Broken,
}

/// How an encoder begins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EncoderSetup {
    /// How large what it makes is. Pictures of other sizes are scaled to it.
    pub size: Size,
    /// Pictures per second, at most.
    pub rate: u32,
    /// Bits per second.
    pub bitrate: u32,
    /// Whether it is a screen rather than a camera.
    pub is_screen: bool,
    /// How it makes them small.
    pub profile: Profile,
}

/// What belongs to a picture and comes back with its encoded form. Encoders only carry it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[expect(missing_docs, reason = "the names of WebRTC")]
pub struct Stamp {
    pub rtp: u32,
    pub render_ms: i64,
    pub ntp_ms: i64,
}

/// An encoded picture.
#[derive(Debug, Clone, Copy)]
pub struct Encoded<'a> {
    /// What came with the picture.
    pub stamp: Stamp,
    /// How large it is.
    pub size: Size,
    /// Whether it can be decoded without any other.
    pub is_key: bool,
    /// As it goes over the network, with start codes.
    pub bytes: &'a [u8],
}

/// Where an encoder puts what it made, from any thread.
pub trait EncoderOutput: Send + Sync {
    /// A picture is ready.
    fn encoded(&self, picture: Encoded<'_>);
    /// A picture will not be encoded.
    fn dropped(&self, stamp: Stamp);
}

/// Makes pictures small.
pub trait Encoder: Send {
    /// What it is, for statistics and logs.
    fn name(&self) -> String;

    /// Whether the graphics card does the work.
    fn is_hardware(&self) -> bool;

    /// Whether it leaves out pictures itself when it spent more bits than there are. WebRTC does
    /// that for all others, and knows less about why there are too many.
    fn holds_rate(&self) -> bool {
        false
    }

    /// Begins, or begins anew with something else.
    ///
    /// # Errors
    ///
    /// If it cannot do this. Another encoder is used then.
    fn start(
        &mut self,
        setup: &EncoderSetup,
        output: Arc<dyn EncoderOutput>,
    ) -> Result<(), CodecError>;

    /// Encodes a picture. What comes out goes to the output, now or later.
    ///
    /// # Errors
    ///
    /// If it does not work any more. Another encoder is used then.
    fn encode(
        &mut self,
        picture: Arc<dyn Picture>,
        stamp: Stamp,
        is_key: bool,
    ) -> Result<(), CodecError>;

    /// How much there is room for, in bits per second, at so many pictures per second.
    fn set_rate(&mut self, bitrate: u32, rate: f64);

    /// Ends. Nothing goes to the output after this returned.
    fn stop(&mut self);
}

/// Where a decoder puts its pictures, from any thread.
pub trait DecoderOutput: Send + Sync {
    /// A picture is ready. It has the time of what it was decoded from.
    fn decoded(&self, picture: Arc<dyn Picture>, rtp: u32);
}

/// Makes pictures of what an encoder made.
pub trait Decoder: Send {
    /// What it is, for statistics and logs.
    fn name(&self) -> String;

    /// Whether the graphics card does the work.
    fn is_hardware(&self) -> bool;

    /// Begins, or begins anew.
    ///
    /// # Errors
    ///
    /// If it cannot be used.
    fn start(&mut self, output: Arc<dyn DecoderOutput>) -> Result<(), CodecError>;

    /// Decodes a picture. What comes out goes to the output, now or later.
    ///
    /// # Errors
    ///
    /// If nothing can be decoded until another key frame.
    fn decode(&mut self, bytes: &[u8], rtp: u32, is_key: bool) -> Result<(), CodecError>;

    /// Ends. Nothing goes to the output after this returned.
    fn stop(&mut self);
}

/// The codecs of a computer for H.264 and H.265. All others are those of WebRTC.
pub trait Codecs: Send + Sync {
    /// What can be encoded, the best first.
    fn encodes(&self) -> Vec<Profile>;
    /// What can be decoded.
    fn decodes(&self) -> Vec<Profile>;
    /// Makes an encoder.
    fn encoder(&self, profile: Profile) -> Option<Box<dyn Encoder>>;
    /// Makes a decoder.
    fn decoder(&self, profile: Profile) -> Option<Box<dyn Decoder>>;
    /// Makes a decoder for VP9, where WebRTC has none itself: on phones.
    fn vp9_decoder(&self) -> Option<Box<dyn Decoder>> {
        None
    }
}
