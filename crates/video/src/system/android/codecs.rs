//! The codecs of the phone, through `MediaCodec`.

use std::sync::Arc;

use ndk::media::media_format::MediaFormat;
use veyvox_java::{Codec, Coding, Question, bridge};

use super::{decoder::PhoneDecoder, encoder::PhoneEncoder};
use crate::{Codecs, Decoder, Encoder, Profile, Size, planes::Places};

/// What Android calls a way of coding.
pub(super) const fn mime(coding: Coding) -> &'static str {
    match coding {
        Coding::H264 => "video/avc",
        Coding::H265 => "video/hevc",
        Coding::Vp9 => "video/x-vnd.on2.vp9",
    }
}

/// Two planes, of which the second has both colours. Every encoder of a phone knows one of
/// these two, and this one costs less.
pub(super) const IN_TURN: i32 = 21;
/// Three planes.
pub(super) const APART: i32 = 19;
/// Whichever of those the phone likes best.
pub(super) const ANY: i32 = 0x7F42_0888;
/// As [`IN_TURN`], with two bytes for each number, of which the second says more: what films
/// with ten bits become.
pub(super) const DEEP: i32 = 54;

/// `MediaCodecInfo.CodecProfileLevel`.
const BASELINE: i32 = 1;
const HIGH: i32 = 8;
const CONSTRAINED_BASELINE: i32 = 0x1_0000;
/// `HEVCProfileMain`. It has the number of [`BASELINE`], which is one of H.264.
const MAIN: i32 = 1;

/// What a profile belongs to.
pub(super) const fn coding(profile: Profile) -> Coding {
    match profile {
        Profile::Hevc => Coding::H265,
        Profile::High | Profile::ConstrainedBaseline => Coding::H264,
    }
}

/// How Android calls the tools of a profile.
pub(super) fn number_of(profile: Profile, codec: &Codec) -> Option<i32> {
    let numbers: &[i32] = match profile {
        Profile::Hevc => &[MAIN],
        Profile::High => &[HIGH],
        // What encoders of phones call baseline has none of what is not in the smaller one.
        Profile::ConstrainedBaseline => &[CONSTRAINED_BASELINE, BASELINE],
    };
    numbers
        .iter()
        .copied()
        .find(|it| codec.profiles.contains(it))
}

/// The codecs of this phone.
///
/// WebRTC has nothing for H.264 here and no decoder for VP9, so whatever can be had is used: a
/// screen is sent as H.264. The few phones whose chip does not encode it have the one that
/// Android brings itself, which costs more. H.265 is only used where the chip does it: without
/// that the processor would be too slow, and H.264 is there.
pub(crate) fn codecs() -> Arc<dyn Codecs> {
    let all: Vec<Codec> = bridge::ask(&Question::Codecs).unwrap_or_default();
    let mut found = PhoneCodecs::default();
    for codec in all {
        let place = match (codec.coding, codec.encodes) {
            (Coding::H264, true) => &mut found.encoder,
            (Coding::H264, false) => &mut found.decoder,
            (Coding::H265, true) if codec.is_hardware => &mut found.h265_encoder,
            (Coding::H265, false) if codec.is_hardware => &mut found.h265_decoder,
            (Coding::Vp9, false) => &mut found.vp9_decoder,
            _ => continue,
        };
        // The phone puts the best first, and a chip is better than none.
        let is_better = place
            .as_ref()
            .is_none_or(|there| codec.is_hardware && !there.is_hardware);
        if is_better {
            *place = Some(codec);
        }
    }
    tracing::info!(?found, "codecs of the phone");
    Arc::new(found)
}

#[derive(Debug, Default)]
struct PhoneCodecs {
    encoder: Option<Codec>,
    decoder: Option<Codec>,
    h265_encoder: Option<Codec>,
    h265_decoder: Option<Codec>,
    vp9_decoder: Option<Codec>,
}

/// The best first.
const PROFILES: [Profile; 3] = [Profile::Hevc, Profile::High, Profile::ConstrainedBaseline];

impl PhoneCodecs {
    const fn encoder_of(&self, profile: Profile) -> Option<&Codec> {
        match coding(profile) {
            Coding::H265 => self.h265_encoder.as_ref(),
            _ => self.encoder.as_ref(),
        }
    }

    const fn decoder_of(&self, profile: Profile) -> Option<&Codec> {
        match coding(profile) {
            Coding::H265 => self.h265_decoder.as_ref(),
            _ => self.decoder.as_ref(),
        }
    }
}

impl Codecs for PhoneCodecs {
    fn encodes(&self) -> Vec<Profile> {
        let can = |profile: &Profile| {
            let codec = self.encoder_of(*profile);
            codec.is_some_and(|codec| number_of(*profile, codec).is_some())
        };
        PROFILES.into_iter().filter(can).collect()
    }

    fn decodes(&self) -> Vec<Profile> {
        let can = |profile: &Profile| {
            self.decoder_of(*profile).is_some_and(|codec| {
                // Whoever reads H.264 at all reads the smaller one, and does not always say so.
                *profile == Profile::ConstrainedBaseline || number_of(*profile, codec).is_some()
            })
        };
        PROFILES.into_iter().filter(can).collect()
    }

    fn encoder(&self, profile: Profile) -> Option<Box<dyn Encoder>> {
        let codec = self.encoder_of(profile)?;
        number_of(profile, codec)?;
        Some(Box::new(PhoneEncoder::new(codec.clone(), profile)))
    }

    fn decoder(&self, profile: Profile) -> Option<Box<dyn Decoder>> {
        let codec = self.decoder_of(profile)?;
        Some(Box::new(PhoneDecoder::new(codec.clone())))
    }

    fn vp9_decoder(&self) -> Option<Box<dyn Decoder>> {
        let codec = self.vp9_decoder.as_ref()?;
        Some(Box::new(PhoneDecoder::new(codec.clone())))
    }
}

/// How a codec has pictures in its memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Room {
    pub(super) colours: i32,
    /// Bytes from one line to the next.
    pub(super) stride: usize,
    /// Lines from the beginning to that of the colours.
    pub(super) lines: usize,
}

impl Room {
    /// What a format says, or what is usual where it says nothing.
    pub(super) fn of(format: &MediaFormat, size: Size) -> Self {
        let number = |key| format.i32(key).and_then(|it| usize::try_from(it).ok());
        let at_least = |key, least: u32| number(key).unwrap_or(0).max(least as usize);
        let colours = format.i32("color-format").unwrap_or(IN_TURN);
        let width = if colours == DEEP { 2 } else { 1 } * size.width;
        Self {
            colours,
            stride: at_least("stride", width),
            lines: at_least("slice-height", size.height),
        }
    }

    /// Where the colours begin, and how far their lines are from each other.
    pub(super) fn places(self) -> Places {
        let start = self.stride * self.lines;
        if self.colours == APART {
            let stride = self.stride.div_ceil(2);
            let each = stride * self.lines.div_ceil(2);
            return Places {
                light: 0,
                light_step: 1,
                light_stride: self.stride,
                blue: start,
                red: start + each,
                stride,
                step: 1,
            };
        }
        if self.colours == DEEP {
            return Places {
                light: 1,
                light_step: 2,
                light_stride: self.stride,
                blue: start + 1,
                red: start + 3,
                stride: self.stride,
                step: 4,
            };
        }
        Places {
            light: 0,
            light_step: 1,
            light_stride: self.stride,
            blue: start,
            red: start + 1,
            stride: self.stride,
            step: 2,
        }
    }
}
