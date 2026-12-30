//! What encodes H.264 where the graphics card does not.

use std::sync::Arc;

use veyvox_video::{
    CodecError, Encoded, Encoder, EncoderOutput, EncoderSetup, Picture, Size, Stamp,
};
use webrtc_sys::builtin_encoder::{BuiltinEncoder, BuiltinSettings, Output};

use crate::pictures::Carried;

/// Encoders that libwebrtc brings, for whoever encodes something without a call.
///
/// Their pictures have the colours of BT.601, and most of them do not say so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtin {
    /// The one of the system. Only computers of Apple have it here: elsewhere the codecs of
    /// `veyvox-video` are what the system has.
    System,
    /// The processor does the work. Everybody has it.
    Software,
}

impl Builtin {
    /// Such an encoder, whether or not this computer has one: that is known when it starts.
    #[must_use]
    pub fn encoder(self) -> Box<dyn Encoder> {
        Box::new(Running {
            kind: self,
            encoder: None,
        })
    }
}

struct Running {
    kind: Builtin,
    encoder: Option<BuiltinEncoder>,
}

/// Says what became of a picture. Its number is all that WebRTC carries with it.
struct Told {
    output: Arc<dyn EncoderOutput>,
    size: Size,
}

const fn stamp(rtp: u32) -> Stamp {
    Stamp {
        rtp,
        render_ms: 0,
        ntp_ms: 0,
    }
}

impl Output for Told {
    fn encoded(&self, bytes: &[u8], number: u32, is_key: bool) {
        self.output.encoded(Encoded {
            stamp: stamp(number),
            size: self.size,
            is_key,
            bytes,
        });
    }

    fn dropped(&self, number: u32) {
        self.output.dropped(stamp(number));
    }
}

impl Encoder for Running {
    fn name(&self) -> String {
        match &self.encoder {
            Some(encoder) => encoder.name(),
            None => format!("{:?}", self.kind),
        }
    }

    fn is_hardware(&self) -> bool {
        self.kind == Builtin::System
    }

    fn start(
        &mut self,
        setup: &EncoderSetup,
        output: Arc<dyn EncoderOutput>,
    ) -> Result<(), CodecError> {
        self.stop();
        let settings = BuiltinSettings {
            width: setup.size.width,
            height: setup.size.height,
            rate: setup.rate.max(1),
            bitrate: setup.bitrate,
            is_software: self.kind == Builtin::Software,
        };
        let told = Told {
            output,
            size: setup.size,
        };
        let encoder = BuiltinEncoder::new(&settings, Box::new(told));
        self.encoder = Some(encoder.ok_or(CodecError::Unsupported("to encode this"))?);
        Ok(())
    }

    /// What comes back has only the number of the stamp.
    fn encode(
        &mut self,
        picture: Arc<dyn Picture>,
        stamp: Stamp,
        is_key: bool,
    ) -> Result<(), CodecError> {
        let encoder = self.encoder.as_mut();
        let encoder = encoder.ok_or(CodecError::Unsupported("to encode before it started"))?;
        let picture = Arc::new(Carried(picture));
        if encoder.encode(picture, stamp.rtp, stamp.render_ms * 1_000, is_key) {
            Ok(())
        } else {
            Err(CodecError::Failed("it does not take a picture".to_owned()))
        }
    }

    fn set_rate(&mut self, bitrate: u32, rate: f64) {
        if let Some(encoder) = &mut self.encoder {
            encoder.set_rate(bitrate, rate);
        }
    }

    fn stop(&mut self) {
        self.encoder = None;
    }
}
