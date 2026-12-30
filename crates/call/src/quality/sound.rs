//! How voices are encoded.
//!
//! Lost packets are repaired twice over: the next packet carries a coarse copy (FEC), and
//! there is usually time to ask for the packet itself (NACK). Silence is sent like speech:
//! leaving it out saves little and clips the first syllable after a pause.

use crate::engine::{Keep, Layer, Outgoing};

/// What a voice channel can be set to.
pub const VOICE_KBPS: [i64; 3] = [64, 128, 256];
/// Clear speech with room for its repairs: a call without a chosen quality.
const DEFAULT_VOICE_KBPS: u32 = 48;

/// The quality of a voice channel. Anything else than one of the choices is the usual one.
#[must_use]
pub fn microphone_layer(kbps: Option<i64>) -> Layer {
    let kbps = kbps
        .filter(|kbps| VOICE_KBPS.contains(kbps))
        .and_then(|kbps| u32::try_from(kbps).ok())
        .unwrap_or(DEFAULT_VOICE_KBPS);
    Layer::sound(kbps * 1_000)
}

/// How a microphone is sent.
#[must_use]
pub fn microphone_outgoing(kbps: Option<i64>) -> Outgoing {
    sound(microphone_layer(kbps), false)
}

pub(super) fn sound(layer: Layer, is_stereo: bool) -> Outgoing {
    Outgoing {
        layers: vec![layer],
        sizes: Vec::new(),
        codec: None,
        is_stereo,
        keep: Keep::Balanced,
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::none(None, 48_000)]
    #[case::one_of_the_choices(Some(128), 128_000)]
    #[case::none_of_them(Some(7), 48_000)]
    fn a_voice_follows_its_channel(#[case] kbps: Option<i64>, #[case] bitrate: u32) {
        let outgoing = microphone_outgoing(kbps);

        assert_eq!(outgoing.layers, [Layer::sound(bitrate)]);
        assert!(!outgoing.is_stereo);
    }
}
