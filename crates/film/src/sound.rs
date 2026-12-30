//! Sound that is taken over as it is.

use mp4_atom::{Audio, Codec, Dops, Mp4a, Opus, esds};

/// What [`DecoderConfig`](esds::DecoderConfig) calls AAC, in the two ways it has.
const AAC: [u8; 4] = [0x40, 0x66, 0x67, 0x68];
const IS_SOUND: u8 = 5;
const SAMPLE_BITS: u16 = 16;

/// Whether everybody can play it in an MP4.
pub(crate) fn is_known(codec: &Codec) -> bool {
    match codec {
        Codec::Mp4a(sound) => AAC.contains(&sound.esds.es_desc.dec_config.object_type_indication),
        Codec::Opus(_) => true,
        _ => false,
    }
}

fn audio(channels: u16, rate: u32) -> Audio {
    Audio {
        data_reference_index: 1,
        channel_count: channels,
        sample_size: SAMPLE_BITS,
        // Higher ones do not fit. Decoders read it from what is their own.
        sample_rate: u16::try_from(rate).unwrap_or(0).into(),
    }
}

/// AAC as another kind of file says it.
pub(crate) fn aac(config: &[u8], channels: u16, rate: u32) -> Codec {
    let config = esds::DecoderSpecific {
        raw: config.to_vec(),
        ..Default::default()
    };
    let decoder = esds::DecoderConfig {
        object_type_indication: AAC[0],
        stream_type: IS_SOUND,
        dec_specific: Some(config),
        ..Default::default()
    };
    Codec::Mp4a(Mp4a {
        audio: audio(channels, rate),
        esds: esds::Esds {
            es_desc: esds::EsDescriptor {
                dec_config: decoder,
                ..Default::default()
            },
        },
        btrt: None,
        taic: None,
    })
}

/// Opus as another kind of file says it. `None` for more than two channels, or if it is broken.
pub(crate) fn opus(config: &[u8]) -> Option<Codec> {
    let config = config.strip_prefix(b"OpusHead")?;
    let [
        _,
        channels,
        skip_low,
        skip_high,
        rate @ ..,
        gain_low,
        gain_high,
        0,
    ] = config
    else {
        return None;
    };
    let head = Dops {
        output_channel_count: *channels,
        pre_skip: u16::from_le_bytes([*skip_low, *skip_high]),
        input_sample_rate: u32::from_le_bytes(rate.try_into().ok()?),
        output_gain: i16::from_le_bytes([*gain_low, *gain_high]),
        channel_mapping: None,
    };
    Some(Codec::Opus(Opus {
        audio: audio(u16::from(*channels), OPUS_RATE),
        dops: head,
        btrt: None,
    }))
}

/// Opus always counts so many samples a second.
pub(crate) const OPUS_RATE: u32 = 48_000;

/// How many samples a packet of Opus has, as RFC 6716 says it in section 3.1.
pub(crate) fn opus_length(packet: &[u8]) -> Option<u32> {
    let kind = packet.first()?;
    let config = kind >> 3;
    let one = match config {
        0..12 => [480, 960, 1920, 2880][usize::from(config % 4)],
        12..16 => [480, 960][usize::from(config % 2)],
        _ => 120 << (config % 4),
    };
    let count = match kind & 3 {
        0 => 1,
        1 | 2 => 2,
        _ => u32::from(packet.get(1)? & 0x3f),
    };
    Some(one * count)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::silk_of_20_ms(&[1 << 3], Some(960))]
    #[case::hybrid_of_10_ms(&[12 << 3], Some(480))]
    #[case::celt_of_2_5_ms(&[16 << 3], Some(120))]
    #[case::two_of_20_ms(&[(31 << 3) | 1], Some(1920))]
    #[case::three_of_20_ms(&[(31 << 3) | 3, 3], Some(2880))]
    #[case::cut_off(&[3], None)]
    #[case::nothing(&[], None)]
    fn a_packet_of_opus_says_how_long_it_is(#[case] packet: &[u8], #[case] length: Option<u32>) {
        assert_eq!(opus_length(packet), length);
    }

    #[test]
    fn opus_is_said_in_the_way_of_an_mp4() {
        let head = b"OpusHead\x01\x02\x38\x01\x80\xbb\x00\x00\x00\x00\x00";
        let Some(Codec::Opus(opus)) = opus(head) else {
            panic!("it is one")
        };
        assert_eq!(opus.dops.output_channel_count, 2);
        assert_eq!(opus.dops.pre_skip, 312);
        assert_eq!(opus.dops.input_sample_rate, 48_000);
    }

    #[test]
    fn opus_with_many_speakers_is_left_alone() {
        let head =
            b"OpusHead\x01\x06\x38\x01\x80\xbb\x00\x00\x00\x00\x01\x04\x02\x00\x04\x01\x02\x03\x05";
        assert_eq!(opus(head), None);
    }
}
