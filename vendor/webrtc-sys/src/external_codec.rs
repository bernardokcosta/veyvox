//! Pictures and codecs that live outside of libwebrtc.
//!
//! An application that installs an [`ExternalCodecs`] is asked for an encoder or a decoder
//! before libwebrtc uses its own, and libwebrtc does everything around it as it does for
//! the codecs of a platform: simulcast, rate control, key frames, and its own encoder when
//! the external one fails.

use std::{
    any::Any,
    sync::{Arc, OnceLock},
};

use cxx::{SharedPtr, UniquePtr};

use crate::{
    impl_thread_safety,
    video_frame_buffer::ffi::{I420Buffer, VideoFrameBuffer},
};

#[cxx::bridge(namespace = "livekit_ffi")]
pub mod ffi {
    /// A codec with its settings as they are in an SDP.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ExternalFormat {
        pub name: String,
        pub keys: Vec<String>,
        pub values: Vec<String>,
    }

    #[derive(Debug, Clone)]
    pub struct ExternalEncoderSettings {
        pub width: u32,
        pub height: u32,
        pub max_framerate: u32,
        pub start_bitrate_bps: u32,
        pub max_bitrate_bps: u32,
        pub is_screen: bool,
        pub max_qp: u32,
    }

    /// What belongs to a picture and comes back with its encoded form.
    #[derive(Debug, Clone, Copy)]
    pub struct ExternalFrameInfo {
        pub rtp_timestamp: u32,
        pub render_time_ms: i64,
        pub ntp_time_ms: i64,
    }

    #[derive(Debug, Clone, Copy)]
    pub struct ExternalImage {
        pub info: ExternalFrameInfo,
        pub width: u32,
        pub height: u32,
        pub is_key: bool,
    }

    unsafe extern "C++" {
        include!("livekit/external_codec.h");
        include!("livekit/video_frame_buffer.h");

        type VideoFrameBuffer = crate::video_frame_buffer::ffi::VideoFrameBuffer;

        /// Where an encoder puts what it encoded.
        type EncodedSink;
        /// Where a decoder puts its pictures.
        type DecodedSink;

        /// False once nobody waits for it any more.
        fn deliver(self: &EncodedSink, image: &ExternalImage, payload: &[u8]) -> bool;
        /// The picture is not going to be encoded.
        fn drop_frame(self: &EncodedSink, rtp_timestamp: u32);

        fn deliver_picture(self: &DecodedSink, picture: Box<PictureHandle>, rtp_timestamp: u32)
            -> bool;
        fn deliver_buffer(
            self: &DecodedSink,
            buffer: UniquePtr<VideoFrameBuffer>,
            rtp_timestamp: u32,
        ) -> bool;

        fn new_external_buffer(picture: Box<PictureHandle>) -> UniquePtr<VideoFrameBuffer>;
        fn is_external_buffer(buffer: &VideoFrameBuffer) -> bool;
        fn external_picture(buffer: &VideoFrameBuffer) -> Result<&PictureHandle>;
    }

    impl SharedPtr<EncodedSink> {}
    impl SharedPtr<DecodedSink> {}

    extern "Rust" {
        type PictureHandle;
        fn width(self: &PictureHandle) -> u32;
        fn height(self: &PictureHandle) -> u32;
        fn write_i420(
            self: &PictureHandle,
            y: &mut [u8],
            u: &mut [u8],
            v: &mut [u8],
            stride_y: usize,
            stride_uv: usize,
        ) -> bool;
        fn crop_and_scale(
            self: &PictureHandle,
            x: u32,
            y: u32,
            width: u32,
            height: u32,
            scaled_width: u32,
            scaled_height: u32,
        ) -> Box<PictureHandle>;

        type EncoderHandle;
        fn exists(self: &EncoderHandle) -> bool;
        fn implementation(self: &EncoderHandle) -> String;
        fn is_hardware(self: &EncoderHandle) -> bool;
        fn holds_rate(self: &EncoderHandle) -> bool;
        fn init(
            self: &mut EncoderHandle,
            settings: &ExternalEncoderSettings,
            sink: SharedPtr<EncodedSink>,
        ) -> bool;
        fn encode(
            self: &mut EncoderHandle,
            buffer: UniquePtr<VideoFrameBuffer>,
            info: &ExternalFrameInfo,
            is_key: bool,
        ) -> bool;
        fn set_rates(self: &mut EncoderHandle, bitrate_bps: u32, framerate: f64);
        fn release(self: &mut EncoderHandle);

        type DecoderHandle;
        fn exists(self: &DecoderHandle) -> bool;
        fn implementation(self: &DecoderHandle) -> String;
        fn is_hardware(self: &DecoderHandle) -> bool;
        fn init(self: &mut DecoderHandle, sink: SharedPtr<DecodedSink>) -> bool;
        fn decode(self: &mut DecoderHandle, data: &[u8], rtp_timestamp: u32, is_key: bool)
            -> bool;
        fn release(self: &mut DecoderHandle);

        fn external_encoder_formats() -> Vec<ExternalFormat>;
        fn external_decoder_formats() -> Vec<ExternalFormat>;
        fn new_external_encoder(format: &ExternalFormat) -> Box<EncoderHandle>;
        fn new_external_decoder(format: &ExternalFormat) -> Box<DecoderHandle>;
    }
}

impl_thread_safety!(ffi::EncodedSink, Send + Sync);
impl_thread_safety!(ffi::DecodedSink, Send + Sync);

/// A picture libwebrtc carries without looking at it, such as a texture.
pub trait Picture: Any + Send + Sync {
    fn width(&self) -> u32;
    fn height(&self) -> u32;

    /// Copies it to memory, for something that cannot use it as it is. False if that failed.
    fn write_i420(
        &self,
        y: &mut [u8],
        u: &mut [u8],
        v: &mut [u8],
        stride_y: usize,
        stride_uv: usize,
    ) -> bool;

    /// A part of it in another size.
    fn crop_and_scale(
        self: Arc<Self>,
        offset: (u32, u32),
        size: (u32, u32),
        scaled: (u32, u32),
    ) -> Arc<dyn Picture>;

    fn as_any(self: Arc<Self>) -> Arc<dyn Any + Send + Sync>;
}

/// What an encoder is given.
pub enum Frame {
    /// A picture the application made.
    External(Arc<dyn Picture>),
    /// Anything else, in memory.
    Memory(UniquePtr<I420Buffer>),
}

pub trait Encoder: Send {
    fn implementation(&self) -> String;
    fn is_hardware(&self) -> bool;
    /// Whether libwebrtc can leave it to the encoder to spend no more bits than there are.
    fn holds_rate(&self) -> bool;
    /// False if it cannot be used, and libwebrtc is to use its own.
    fn init(
        &mut self,
        settings: &ffi::ExternalEncoderSettings,
        sink: SharedPtr<ffi::EncodedSink>,
    ) -> bool;
    /// False if it failed for good.
    fn encode(&mut self, frame: Frame, info: ffi::ExternalFrameInfo, is_key: bool) -> bool;
    fn set_rates(&mut self, bitrate_bps: u32, framerate: f64);
    /// It is not used until another `init`.
    fn release(&mut self);
}

pub trait Decoder: Send {
    fn implementation(&self) -> String;
    fn is_hardware(&self) -> bool;
    fn init(&mut self, sink: SharedPtr<ffi::DecodedSink>) -> bool;
    /// False if nothing can be decoded until another key frame.
    fn decode(&mut self, data: &[u8], rtp_timestamp: u32, is_key: bool) -> bool;
    fn release(&mut self);
}

/// The codecs of the application.
pub trait ExternalCodecs: Send + Sync {
    fn encoder_formats(&self) -> Vec<ffi::ExternalFormat>;
    fn decoder_formats(&self) -> Vec<ffi::ExternalFormat>;
    fn encoder(&self, format: &ffi::ExternalFormat) -> Option<Box<dyn Encoder>>;
    fn decoder(&self, format: &ffi::ExternalFormat) -> Option<Box<dyn Decoder>>;
}

static CODECS: OnceLock<Box<dyn ExternalCodecs>> = OnceLock::new();

/// Uses these codecs from now on. Has to be called before the first connection is made.
/// False if there are some already.
pub fn install(codecs: Box<dyn ExternalCodecs>) -> bool {
    CODECS.set(codecs).is_ok()
}

fn external_encoder_formats() -> Vec<ffi::ExternalFormat> {
    CODECS.get().map(|codecs| codecs.encoder_formats()).unwrap_or_default()
}

fn external_decoder_formats() -> Vec<ffi::ExternalFormat> {
    CODECS.get().map(|codecs| codecs.decoder_formats()).unwrap_or_default()
}

fn new_external_encoder(format: &ffi::ExternalFormat) -> Box<EncoderHandle> {
    Box::new(EncoderHandle(CODECS.get().and_then(|codecs| codecs.encoder(format))))
}

fn new_external_decoder(format: &ffi::ExternalFormat) -> Box<DecoderHandle> {
    Box::new(DecoderHandle(CODECS.get().and_then(|codecs| codecs.decoder(format))))
}

/// A picture as libwebrtc holds it.
pub struct PictureHandle(Arc<dyn Picture>);

impl PictureHandle {
    fn width(&self) -> u32 {
        self.0.width()
    }

    fn height(&self) -> u32 {
        self.0.height()
    }

    fn write_i420(
        &self,
        y: &mut [u8],
        u: &mut [u8],
        v: &mut [u8],
        stride_y: usize,
        stride_uv: usize,
    ) -> bool {
        self.0.write_i420(y, u, v, stride_y, stride_uv)
    }

    fn crop_and_scale(
        &self,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        scaled_width: u32,
        scaled_height: u32,
    ) -> Box<Self> {
        let scaled = (scaled_width, scaled_height);
        Box::new(Self(Arc::clone(&self.0).crop_and_scale((x, y), (width, height), scaled)))
    }
}

/// Makes a picture something a frame can carry.
pub fn buffer_of(picture: Arc<dyn Picture>) -> UniquePtr<VideoFrameBuffer> {
    ffi::new_external_buffer(Box::new(PictureHandle(picture)))
}

/// The picture a frame carries, if it is one of the application.
pub fn picture_of(buffer: &VideoFrameBuffer) -> Option<Arc<dyn Picture>> {
    if !ffi::is_external_buffer(buffer) {
        return None;
    }
    ffi::external_picture(buffer).ok().map(|handle| Arc::clone(&handle.0))
}

impl ffi::DecodedSink {
    /// Hands on a decoded picture. False once nobody waits for it any more.
    pub fn picture(&self, picture: Arc<dyn Picture>, rtp_timestamp: u32) -> bool {
        self.deliver_picture(Box::new(PictureHandle(picture)), rtp_timestamp)
    }
}

pub struct EncoderHandle(Option<Box<dyn Encoder>>);

impl EncoderHandle {
    fn exists(&self) -> bool {
        self.0.is_some()
    }

    fn implementation(&self) -> String {
        self.0.as_ref().map(|encoder| encoder.implementation()).unwrap_or_default()
    }

    fn is_hardware(&self) -> bool {
        self.0.as_ref().is_some_and(|encoder| encoder.is_hardware())
    }

    fn holds_rate(&self) -> bool {
        self.0.as_ref().is_some_and(|encoder| encoder.holds_rate())
    }

    fn init(
        &mut self,
        settings: &ffi::ExternalEncoderSettings,
        sink: SharedPtr<ffi::EncodedSink>,
    ) -> bool {
        self.0.as_mut().is_some_and(|encoder| encoder.init(settings, sink))
    }

    fn encode(
        &mut self,
        buffer: UniquePtr<VideoFrameBuffer>,
        info: &ffi::ExternalFrameInfo,
        is_key: bool,
    ) -> bool {
        let Some(encoder) = &mut self.0 else {
            return false;
        };
        let frame = match picture_of(&buffer) {
            Some(picture) => Frame::External(picture),
            None => {
                // SAFETY: every buffer that is not external can be converted.
                let memory = unsafe { buffer.to_i420() };
                if memory.is_null() {
                    return false;
                }
                Frame::Memory(memory)
            }
        };
        encoder.encode(frame, *info, is_key)
    }

    fn set_rates(&mut self, bitrate_bps: u32, framerate: f64) {
        if let Some(encoder) = &mut self.0 {
            encoder.set_rates(bitrate_bps, framerate);
        }
    }

    fn release(&mut self) {
        if let Some(encoder) = &mut self.0 {
            encoder.release();
        }
    }
}

pub struct DecoderHandle(Option<Box<dyn Decoder>>);

impl DecoderHandle {
    fn exists(&self) -> bool {
        self.0.is_some()
    }

    fn implementation(&self) -> String {
        self.0.as_ref().map(|decoder| decoder.implementation()).unwrap_or_default()
    }

    fn is_hardware(&self) -> bool {
        self.0.as_ref().is_some_and(|decoder| decoder.is_hardware())
    }

    fn init(&mut self, sink: SharedPtr<ffi::DecodedSink>) -> bool {
        self.0.as_mut().is_some_and(|decoder| decoder.init(sink))
    }

    fn decode(&mut self, data: &[u8], rtp_timestamp: u32, is_key: bool) -> bool {
        self.0.as_mut().is_some_and(|decoder| decoder.decode(data, rtp_timestamp, is_key))
    }

    fn release(&mut self) {
        if let Some(decoder) = &mut self.0 {
            decoder.release();
        }
    }
}
