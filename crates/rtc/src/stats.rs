//! How the connections do.

use std::{collections::HashMap, time::Duration};

use libwebrtc::stats::{
    IceCandidateType, IceServerTransportProtocol, OutboundRtpStats, QualityLimitationReason,
    RtcStats, dictionaries::IceCandidateStats,
};
use veyvox_call::engine::{Counters, HeldBack, Pictures, Report, Stream, Way};
use veyvox_protocol::media::Source;

use crate::Remote;

/// What the connection for sending says.
pub(crate) fn sent(counters: &mut Counters, stats: &[RtcStats], names: &HashMap<String, Source>) {
    for one in stats {
        match one {
            RtcStats::CandidatePair(pair) if pair.candidate_pair.nominated => {
                let pair = &pair.candidate_pair;
                if pair.responses_received > 0 {
                    counters.round_trip_ms = Some(rounded(pair.current_round_trip_time * 1000.0));
                }
                let upload = pair.available_outgoing_bitrate;
                counters.upload_kbps = (upload > 0.0).then(|| rounded(upload / 1000.0));
            }
            RtcStats::RemoteInboundRtp(remote)
                if remote.remote_inbound.round_trip_time_measurements > 0 =>
            {
                #[expect(clippy::cast_possible_truncation, reason = "a share of 100")]
                let lost = (remote.remote_inbound.fraction_lost * 100.0) as f32;
                let most = counters.sent_lost_percent.unwrap_or_default().max(lost);
                counters.sent_lost_percent = Some(most);
            }
            RtcStats::OutboundRtp(outbound) if outbound.stream.kind == "video" => {
                counters.picture_bytes += outbound.sent.bytes_sent;
                let is_screen = names.get(&outbound.outbound.mid) == Some(&Source::Screen);
                if is_screen && outbound.outbound.frames_encoded > 0 {
                    let reason = outbound.outbound.quality_limitation_reason;
                    counters.is_share_overloaded =
                        Some(matches!(reason, QualityLimitationReason::Cpu));
                    let took = Duration::try_from_secs_f64(outbound.outbound.total_encode_time);
                    let took = took.unwrap_or_default().as_millis();
                    counters.share_pictures += u64::from(outbound.outbound.frames_encoded);
                    counters.share_encode_ms += u64::try_from(took).unwrap_or(0);
                    let shown = u64::from(outbound.outbound.frames_encoded);
                    counters.share_shown = counters.share_shown.max(shown);
                    let given = given(stats, &outbound.outbound.media_source_id);
                    counters.share_given = counters.share_given.max(given.into());
                }
            }
            _ => {}
        }
    }
}

/// How many pictures a source has had so far.
fn given(stats: &[RtcStats], id: &str) -> u32 {
    let source = stats.iter().find_map(|it| match it {
        RtcStats::MediaSource(source) if source.rtc.id == id => Some(source.video.frames),
        _ => None,
    });
    source.unwrap_or_default()
}

/// What the connection for receiving says.
pub(crate) fn received(counters: &mut Counters, stats: &[RtcStats]) {
    for stats in stats {
        if let RtcStats::InboundRtp(inbound) = stats {
            counters.received += inbound.received.packets_received;
            // It counts what comes twice as less than nothing.
            counters.lost += u64::try_from(inbound.received.packets_lost).unwrap_or(0);
        }
    }
}

/// Everything about what is sent.
pub(crate) fn report_sent(stats: &[RtcStats], names: &HashMap<String, Source>) -> Report {
    let streams = stats.iter().filter_map(|it| {
        let RtcStats::OutboundRtp(sent) = it else {
            return None;
        };
        let source = *names.get(&sent.outbound.mid)?;
        sent.outbound.active.then(|| Stream {
            ssrc: sent.stream.ssrc,
            user_id: None,
            source,
            codec: codec(stats, &sent.stream.codec_id),
            bytes: sent.sent.bytes_sent,
            received: 0,
            lost: 0,
            jitter_ms: None,
            pictures: (sent.stream.kind == "video").then(|| encoded(sent)),
        })
    });
    Report {
        way: way(stats),
        streams: streams.collect(),
    }
}

fn encoded(sent: &OutboundRtpStats) -> Pictures {
    let sent = &sent.outbound;
    Pictures {
        width: sent.frame_width,
        height: sent.frame_height,
        count: sent.frames_encoded,
        seconds: sent.total_encode_time,
        codec_name: named(&sent.encoder_implementation),
        is_efficient: named(&sent.encoder_implementation).map(|_| sent.power_efficient_encoder),
        quantizers: sent.qp_sum,
        nacks: sent.nack_count,
        plis: sent.pli_count,
        held_back: match sent.quality_limitation_reason {
            QualityLimitationReason::None => None,
            QualityLimitationReason::Cpu => Some(HeldBack::Cpu),
            QualityLimitationReason::Bandwidth => Some(HeldBack::Bandwidth),
            QualityLimitationReason::Other => Some(HeldBack::Other),
        },
        ..Pictures::default()
    }
}

/// Adds everything about what is received.
pub(crate) fn add_received(
    report: &mut Report,
    stats: &[RtcStats],
    names: &HashMap<String, Remote>,
) {
    let streams = stats.iter().filter_map(|it| {
        let RtcStats::InboundRtp(received) = it else {
            return None;
        };
        let Remote { user_id, source } = *names.get(&received.inbound.mid)?;
        let inbound = &received.inbound;
        let pictures = || Pictures {
            width: inbound.frame_width,
            height: inbound.frame_height,
            count: inbound.frames_decoded,
            seconds: inbound.total_decode_time,
            codec_name: named(&inbound.decoder_implementation),
            is_efficient: named(&inbound.decoder_implementation)
                .map(|_| inbound.power_efficient_decoder),
            quantizers: inbound.qp_sum,
            nacks: inbound.nack_count,
            plis: inbound.pli_count,
            freezes: inbound.freeze_count,
            dropped: inbound.frames_dropped,
            held_back: None,
        };
        Some(Stream {
            ssrc: received.stream.ssrc,
            user_id: Some(user_id),
            source,
            codec: codec(stats, &received.stream.codec_id),
            bytes: inbound.bytes_received,
            received: received.received.packets_received,
            lost: u64::try_from(received.received.packets_lost).unwrap_or(0),
            jitter_ms: Some(rounded(received.received.jitter * 1000.0)),
            pictures: (received.stream.kind == "video").then(pictures),
        })
    });
    report.streams.extend(streams);
    if report.way == Way::default() {
        report.way = way(stats);
    }
}

fn named(name: &str) -> Option<String> {
    (!name.is_empty()).then(|| name.to_owned())
}

/// What comes after the kind: `H264` of `video/H264`.
fn codec(stats: &[RtcStats], id: &str) -> Option<String> {
    stats.iter().find_map(|it| match it {
        RtcStats::Codec(codec) if codec.rtc.id == id => {
            let kind = &codec.codec.mime_type;
            named(kind.rsplit('/').next().unwrap_or(kind))
        }
        _ => None,
    })
}

/// The way packets take at the moment.
fn way(stats: &[RtcStats]) -> Way {
    let pair = stats.iter().find_map(|it| match it {
        RtcStats::CandidatePair(pair) if pair.candidate_pair.nominated => {
            Some(&pair.candidate_pair)
        }
        _ => None,
    });
    let Some(pair) = pair else {
        return Way::default();
    };
    let here = stats.iter().find_map(|it| match it {
        RtcStats::LocalCandidate(it) if it.rtc.id == pair.local_candidate_id => {
            Some(&it.local_candidate)
        }
        _ => None,
    });
    let there = stats.iter().find_map(|it| match it {
        RtcStats::RemoteCandidate(it) if it.rtc.id == pair.remote_candidate_id => {
            Some(&it.remote_candidate)
        }
        _ => None,
    });
    // Only the end on this side knows that a relay is in between, and how it is reached.
    let is_relayed = |it: &&IceCandidateStats| it.candidate_type == Some(IceCandidateType::Relay);
    let relay = here.filter(is_relayed);
    let protocol = match relay.and_then(|it| it.relay_protocol) {
        Some(IceServerTransportProtocol::Udp) => Some("udp".to_owned()),
        Some(IceServerTransportProtocol::Tcp) => Some("tcp".to_owned()),
        Some(IceServerTransportProtocol::Tls) => Some("tls".to_owned()),
        None => relay.or(there).and_then(|it| named(&it.protocol)),
    };
    let kind = relay.or(there).and_then(|it| it.candidate_type);
    let kind = kind.map(|kind| match kind {
        IceCandidateType::Host => "host",
        IceCandidateType::Srflx => "srflx",
        IceCandidateType::Prflx => "prflx",
        IceCandidateType::Relay => "relay",
    });
    Way {
        round_trip_ms: (pair.responses_received > 0)
            .then(|| rounded(pair.current_round_trip_time * 1000.0)),
        address: there.and_then(|it| named(&it.address)),
        protocol,
        kind: kind.map(str::to_owned),
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a time or a speed, which a cast keeps in range"
)]
fn rounded(value: f64) -> u32 {
    value.round() as u32
}
