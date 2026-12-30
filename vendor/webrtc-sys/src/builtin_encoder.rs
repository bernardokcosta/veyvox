//! The H.264 encoders of libwebrtc without a call: the one of Apple, and OpenH264, which
//! works on the processor of every computer.

use std::sync::Arc;

use cxx::UniquePtr;

use crate::{
    external_codec::{Picture, buffer_of},
    impl_thread_safety,
};

#[cxx::bridge(namespace = "livekit_ffi")]
pub mod ffi {
    /// How an encoder begins.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct BuiltinSettings {
        pub width: u32,
        pub height: u32,
        /// Pictures per second.
        pub rate: u32,
        /// Bits per second.
        pub bitrate: u32,
        /// Whether the processor does the work, or what the system has for it.
        pub is_software: bool,
    }

    unsafe extern "C++" {
        include!("livekit/builtin_encoder.h");
        include!("livekit/video_frame_buffer.h");

        type VideoFrameBuffer = crate::video_frame_buffer::ffi::VideoFrameBuffer;
        type BuiltinEncoder;

        /// Null if there is none, or it cannot do this.
        fn new_builtin_encoder(
            settings: &BuiltinSettings,
            output: Box<OutputHandle>,
        ) -> UniquePtr<BuiltinEncoder>;

        fn name(self: &BuiltinEncoder) -> String;
        fn encode(
            self: Pin<&mut BuiltinEncoder>,
            buffer: &VideoFrameBuffer,
            number: u32,
            at_us: i64,
            is_key: bool,
        ) -> bool;
        fn set_rate(self: Pin<&mut BuiltinEncoder>, bitrate: u32, rate: f64);
    }

    extern "Rust" {
        type OutputHandle;
        fn encoded(self: &OutputHandle, bytes: &[u8], number: u32, is_key: bool);
        fn dropped(self: &OutputHandle, number: u32);
    }
}

pub use ffi::BuiltinSettings;

impl_thread_safety!(ffi::BuiltinEncoder, Send);

/// Where what was encoded goes, from any thread.
pub trait Output: Send + Sync {
    /// The picture with this number, with start codes. A key picture needs no other.
    fn encoded(&self, bytes: &[u8], number: u32, is_key: bool);
    /// The picture will not be encoded.
    fn dropped(&self, number: u32);
}

pub struct OutputHandle(Box<dyn Output>);

impl OutputHandle {
    fn encoded(&self, bytes: &[u8], number: u32, is_key: bool) {
        self.0.encoded(bytes, number, is_key);
    }

    fn dropped(&self, number: u32) {
        self.0.dropped(number);
    }
}

/// An encoder. Nothing comes out of it any more once it is dropped.
pub struct BuiltinEncoder(UniquePtr<ffi::BuiltinEncoder>);

impl BuiltinEncoder {
    /// Begins. `None` if there is no such encoder, or it cannot do this.
    pub fn new(settings: &BuiltinSettings, output: Box<dyn Output>) -> Option<Self> {
        let encoder = ffi::new_builtin_encoder(settings, Box::new(OutputHandle(output)));
        (!encoder.is_null()).then_some(Self(encoder))
    }

    pub fn name(&self) -> String {
        self.0.name()
    }

    /// Encodes a picture that is seen at this time. Whether it was taken.
    pub fn encode(
        &mut self,
        picture: Arc<dyn Picture>,
        number: u32,
        at_us: i64,
        is_key: bool,
    ) -> bool {
        let buffer = buffer_of(picture);
        buffer.as_ref().is_some_and(|buffer| self.0.pin_mut().encode(buffer, number, at_us, is_key))
    }

    /// How much there is room for, in bits per second, at so many pictures per second.
    pub fn set_rate(&mut self, bitrate: u32, rate: f64) {
        self.0.pin_mut().set_rate(bitrate, rate);
    }
}
