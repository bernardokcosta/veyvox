//! What sound and pictures may be encoded with. A client picks from it what it can.

use std::num::{NonZeroU8, NonZeroU32};

use mediasoup::prelude::*;

const SOUND_RATE: NonZeroU32 = NonZeroU32::new(48_000).unwrap();
const PICTURE_RATE: NonZeroU32 = NonZeroU32::new(90_000).unwrap();
const STEREO: NonZeroU8 = NonZeroU8::new(2).unwrap();

/// The payload type of Opus, which the sound of bots is packed with.
pub const OPUS_PAYLOAD_TYPE: u8 = 100;

/// Everything a call takes. The first video codec a client can send is what it uses
/// unless it chooses.
pub fn all() -> Vec<RouterRtpCodecCapability> {
    vec![
        RouterRtpCodecCapability::Audio {
            mime_type: MimeTypeAudio::Opus,
            preferred_payload_type: Some(OPUS_PAYLOAD_TYPE),
            clock_rate: SOUND_RATE,
            channels: STEREO,
            // Each packet also holds the one before it in low quality, so that a lost
            // one is heard without waiting for it to be sent again.
            parameters: RtpCodecParametersParameters::from([("useinbandfec", 1_u32.into())]),
            rtcp_feedback: vec![RtcpFeedback::Nack, RtcpFeedback::TransportCc],
        },
        // High, then the one everything can decode.
        h264("640032"),
        h264("42e01f"),
        picture(
            MimeTypeVideo::Vp9,
            RtpCodecParametersParameters::from([("profile-id", 0_u32.into())]),
        ),
        picture(MimeTypeVideo::Vp8, RtpCodecParametersParameters::default()),
        picture(MimeTypeVideo::AV1, RtpCodecParametersParameters::default()),
        // The main profile, up to 4K with 60 pictures per second. Only who asks for it sends it.
        picture(
            MimeTypeVideo::H265,
            RtpCodecParametersParameters::from([
                ("profile-id", 1_u32.into()),
                ("tier-flag", 0_u32.into()),
                ("level-id", 153_u32.into()),
                ("tx-mode", "SRST".into()),
            ]),
        ),
    ]
}

fn h264(profile_level_id: &'static str) -> RouterRtpCodecCapability {
    picture(
        MimeTypeVideo::H264,
        RtpCodecParametersParameters::from([
            ("packetization-mode", 1_u32.into()),
            ("level-asymmetry-allowed", 1_u32.into()),
            ("profile-level-id", profile_level_id.into()),
        ]),
    )
}

fn picture(
    mime_type: MimeTypeVideo,
    parameters: RtpCodecParametersParameters,
) -> RouterRtpCodecCapability {
    RouterRtpCodecCapability::Video {
        mime_type,
        preferred_payload_type: None,
        clock_rate: PICTURE_RATE,
        parameters,
        rtcp_feedback: vec![
            RtcpFeedback::Nack,
            RtcpFeedback::NackPli,
            RtcpFeedback::CcmFir,
            RtcpFeedback::TransportCc,
        ],
    }
}
