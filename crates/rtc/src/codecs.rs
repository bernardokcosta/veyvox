//! Lets WebRTC use the codecs of `veyvox-video`.

use std::sync::Arc;

use cxx::SharedPtr;
use veyvox_video::{
    CodecError, Codecs, Decoder, DecoderOutput, Encoded, Encoder, EncoderOutput, EncoderSetup,
    Picture, Profile, Size, Stamp,
};
use webrtc_sys::external_codec::{
    self as external, ExternalCodecs, Frame,
    ffi::{
        DecodedSink, EncodedSink, ExternalEncoderSettings, ExternalFormat, ExternalFrameInfo,
        ExternalImage,
    },
};

use crate::pictures::{Carried, Lent, uncarried};

const NAME: &str = "H264";
const PROFILE: &str = "profile-level-id";
const VP9: &str = "VP9";
const H265: &str = "H265";
/// Level 5.2: everything up to 4K with 60 pictures per second.
const LEVEL: &str = "34";

/// The profiles of H.264, and how they begin in SDP.
const PROFILES: [(Profile, &str); 2] = [
    (Profile::High, "6400"),
    (Profile::ConstrainedBaseline, "42e0"),
];

fn format(profile: Profile) -> ExternalFormat {
    let named = PROFILES.into_iter().find(|(one, _)| *one == profile);
    let Some((_, start)) = named else {
        return h265();
    };
    let settings = [
        ("level-asymmetry-allowed", "1".to_owned()),
        ("packetization-mode", "1".to_owned()),
        (PROFILE, format!("{start}{LEVEL}")),
    ];
    let (keys, values) = settings
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .unzip();
    ExternalFormat {
        name: NAME.to_owned(),
        keys,
        values,
    }
}

/// H.265 with eight bits for each number.
fn h265() -> ExternalFormat {
    let settings = [
        ("profile-id", "1"),
        ("tier-flag", "0"),
        // Level 5.1: everything up to 4K with 60 pictures per second.
        ("level-id", "153"),
        ("tx-mode", "SRST"),
    ];
    let settings = settings.map(|(key, value)| (key.to_owned(), value.to_owned()));
    let (keys, values) = settings.into_iter().unzip();
    ExternalFormat {
        name: H265.to_owned(),
        keys,
        values,
    }
}

/// VP9 with eight bits for each number, which is what everybody sends.
fn vp9() -> ExternalFormat {
    ExternalFormat {
        name: VP9.to_owned(),
        keys: vec!["profile-id".to_owned()],
        values: vec!["0".to_owned()],
    }
}

/// The profile WebRTC asks for, if it is one of ours. All levels are.
fn profile_of(format: &ExternalFormat) -> Option<Profile> {
    if format.name.eq_ignore_ascii_case(H265) {
        return Some(Profile::Hevc);
    }
    if !format.name.eq_ignore_ascii_case(NAME) {
        return None;
    }
    let mut settings = format.keys.iter().zip(&format.values);
    let (_, level) = settings.find(|(key, _)| *key == PROFILE)?;
    let level = level.to_ascii_lowercase();
    let found = PROFILES
        .into_iter()
        .find(|(_, start)| level.starts_with(start));
    found.map(|(profile, _)| profile)
}

pub(crate) fn install(codecs: Arc<dyn Codecs>) -> bool {
    external::install(Box::new(Installed(codecs)))
}

struct Installed(Arc<dyn Codecs>);

impl ExternalCodecs for Installed {
    fn encoder_formats(&self) -> Vec<ExternalFormat> {
        self.0.encodes().into_iter().map(format).collect()
    }

    fn decoder_formats(&self) -> Vec<ExternalFormat> {
        let mut formats: Vec<_> = self.0.decodes().into_iter().map(format).collect();
        if self.0.vp9_decoder().is_some() {
            formats.push(vp9());
        }
        formats
    }

    fn encoder(&self, format: &ExternalFormat) -> Option<Box<dyn external::Encoder>> {
        let profile = profile_of(format).filter(|one| self.0.encodes().contains(one))?;
        let encoder = self.0.encoder(profile)?;
        Some(Box::new(Encoding { encoder, profile }))
    }

    fn decoder(&self, format: &ExternalFormat) -> Option<Box<dyn external::Decoder>> {
        if format.name.eq_ignore_ascii_case(VP9) {
            return Some(Box::new(Decoding(self.0.vp9_decoder()?)));
        }
        let profile = profile_of(format)?;
        Some(Box::new(Decoding(self.0.decoder(profile)?)))
    }
}

struct Encoding {
    encoder: Box<dyn Encoder>,
    profile: Profile,
}

impl external::Encoder for Encoding {
    fn implementation(&self) -> String {
        self.encoder.name()
    }

    fn is_hardware(&self) -> bool {
        self.encoder.is_hardware()
    }

    fn holds_rate(&self) -> bool {
        self.encoder.holds_rate()
    }

    fn init(&mut self, settings: &ExternalEncoderSettings, sink: SharedPtr<EncodedSink>) -> bool {
        let setup = EncoderSetup {
            size: Size::new(settings.width, settings.height),
            rate: settings.max_framerate,
            bitrate: settings.start_bitrate_bps,
            is_screen: settings.is_screen,
            profile: self.profile,
        };
        let started = self.encoder.start(&setup, Arc::new(EncodedTo(sink)));
        if let Err(error) = &started {
            tracing::warn!(encoder = self.encoder.name(), ?setup, %error, "cannot encode");
        }
        started.is_ok()
    }

    fn encode(&mut self, frame: Frame, info: ExternalFrameInfo, is_key: bool) -> bool {
        let picture: Option<Arc<dyn Picture>> = match frame {
            Frame::External(picture) => uncarried(picture),
            Frame::Memory(buffer) => match Lent::new(buffer) {
                Some(picture) => Some(Arc::new(picture)),
                None => None,
            },
        };
        let Some(picture) = picture else {
            return false;
        };

        let stamp = Stamp {
            rtp: info.rtp_timestamp,
            render_ms: info.render_time_ms,
            ntp_ms: info.ntp_time_ms,
        };
        let encoded = self.encoder.encode(picture, stamp, is_key);
        if let Err(error) = &encoded {
            tracing::warn!(encoder = self.encoder.name(), %error, "does not encode any more");
        }
        encoded.is_ok()
    }

    fn set_rates(&mut self, bitrate_bps: u32, framerate: f64) {
        self.encoder.set_rate(bitrate_bps, framerate);
    }

    fn release(&mut self) {
        self.encoder.stop();
    }
}

struct EncodedTo(SharedPtr<EncodedSink>);

impl EncoderOutput for EncodedTo {
    fn encoded(&self, picture: Encoded<'_>) {
        let image = ExternalImage {
            info: ExternalFrameInfo {
                rtp_timestamp: picture.stamp.rtp,
                render_time_ms: picture.stamp.render_ms,
                ntp_time_ms: picture.stamp.ntp_ms,
            },
            width: picture.size.width,
            height: picture.size.height,
            is_key: picture.is_key,
        };
        self.0.deliver(&image, picture.bytes);
    }

    fn dropped(&self, stamp: Stamp) {
        self.0.drop_frame(stamp.rtp);
    }
}

struct Decoding(Box<dyn Decoder>);

impl external::Decoder for Decoding {
    fn implementation(&self) -> String {
        self.0.name()
    }

    fn is_hardware(&self) -> bool {
        self.0.is_hardware()
    }

    fn init(&mut self, sink: SharedPtr<DecodedSink>) -> bool {
        let started = self.0.start(Arc::new(DecodedTo(sink)));
        if let Err(error) = &started {
            tracing::warn!(decoder = self.0.name(), %error, "cannot decode");
        }
        started.is_ok()
    }

    fn decode(&mut self, data: &[u8], rtp_timestamp: u32, is_key: bool) -> bool {
        match self.0.decode(data, rtp_timestamp, is_key) {
            Ok(()) => true,
            // Happens at the start and after losses; WebRTC asks for a key frame then.
            Err(CodecError::Broken) => false,
            Err(error) => {
                tracing::warn!(decoder = self.0.name(), %error, "cannot decode a picture");
                false
            }
        }
    }

    fn release(&mut self) {
        self.0.stop();
    }
}

struct DecodedTo(SharedPtr<DecodedSink>);

impl DecoderOutput for DecodedTo {
    fn decoded(&self, picture: Arc<dyn Picture>, rtp: u32) {
        self.0.picture(Arc::new(Carried(picture)), rtp);
    }
}
