//! How the connections do, from what a browser counts.

use std::collections::HashMap;

use serde::Deserialize;
use veyvox_call::engine::{Counters, HeldBack, Pictures, Report, Stream, Way};
use veyvox_domain::ids::UserId;
use veyvox_protocol::media::Source;

/// Something that somebody else sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Remote {
    pub(crate) user_id: UserId,
    pub(crate) source: Source,
}

/// Everything a browser counts, by the ids it gives them.
pub(crate) type Stats = HashMap<String, Stat>;

/// One thing that is counted. Which numbers there are depends on what it is.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Stat {
    #[serde(rename = "type")]
    what: String,
    kind: Option<String>,
    mid: Option<String>,
    ssrc: Option<u32>,
    codec_id: Option<String>,
    mime_type: Option<String>,

    nominated: bool,
    state: Option<String>,
    responses_received: f64,
    current_round_trip_time: Option<f64>,
    available_outgoing_bitrate: Option<f64>,
    local_candidate_id: String,
    remote_candidate_id: String,
    address: Option<String>,
    protocol: Option<String>,
    relay_protocol: Option<String>,
    candidate_type: Option<String>,

    fraction_lost: Option<f64>,
    round_trip_time_measurements: Option<f64>,
    bytes_sent: f64,
    bytes_received: f64,
    packets_received: f64,
    packets_lost: f64,
    jitter: Option<f64>,

    active: Option<bool>,
    frame_width: f64,
    frame_height: f64,
    frames_encoded: f64,
    /// How many pictures a source has had.
    frames: f64,
    media_source_id: Option<String>,
    frames_decoded: f64,
    frames_dropped: f64,
    freeze_count: f64,
    total_encode_time: f64,
    total_decode_time: f64,
    encoder_implementation: Option<String>,
    decoder_implementation: Option<String>,
    power_efficient_encoder: Option<bool>,
    power_efficient_decoder: Option<bool>,
    qp_sum: f64,
    nack_count: f64,
    pli_count: f64,
    quality_limitation_reason: Option<String>,
}

impl Stat {
    fn is_video(&self) -> bool {
        self.kind.as_deref() == Some("video")
    }

    fn round_trip_ms(&self) -> Option<u32> {
        let seconds = self
            .current_round_trip_time
            .filter(|_| self.responses_received > 0.0);
        seconds.map(|seconds| whole(seconds * 1000.0))
    }

    fn source<T: Copy>(&self, names: &HashMap<String, T>) -> Option<T> {
        names.get(self.mid.as_ref()?).copied()
    }
}

/// The pair of addresses that is used.
fn pair(stats: &Stats) -> Option<&Stat> {
    stats.values().find(|it| {
        let works = it.state.as_deref().is_none_or(|state| state == "succeeded");
        it.what == "candidate-pair" && it.nominated && works
    })
}

/// What the connection for sending says.
pub(crate) fn sent(counters: &mut Counters, stats: &Stats, names: &HashMap<String, Source>) {
    if let Some(pair) = pair(stats) {
        counters.round_trip_ms = pair.round_trip_ms();
        let upload = pair
            .available_outgoing_bitrate
            .filter(|upload| *upload > 0.0);
        counters.upload_kbps = upload.map(|upload| whole(upload / 1000.0));
    }
    for stat in stats.values() {
        match stat.what.as_str() {
            "remote-inbound-rtp" if stat.round_trip_time_measurements != Some(0.0) => {
                let Some(lost) = stat.fraction_lost else {
                    continue;
                };
                #[expect(clippy::cast_possible_truncation, reason = "a share of 100")]
                let lost = (lost * 100.0) as f32;
                let most = counters.sent_lost_percent.unwrap_or_default().max(lost);
                counters.sent_lost_percent = Some(most);
            }
            "outbound-rtp" if stat.is_video() => {
                counters.picture_bytes += many(stat.bytes_sent);
                let is_screen = stat.source(names) == Some(Source::Screen);
                if is_screen && stat.frames_encoded > 0.0 {
                    let is_slow = stat.quality_limitation_reason.as_deref() == Some("cpu");
                    let others = counters.is_share_overloaded.unwrap_or_default();
                    counters.is_share_overloaded = Some(is_slow || others);
                    counters.share_pictures += many(stat.frames_encoded);
                    counters.share_encode_ms += many(stat.total_encode_time * 1000.0);
                    counters.share_shown = counters.share_shown.max(many(stat.frames_encoded));
                    let given = stat.media_source_id.as_ref().and_then(|id| stats.get(id));
                    let given = given.map_or(0, |source| many(source.frames));
                    counters.share_given = counters.share_given.max(given);
                }
            }
            _ => {}
        }
    }
}

/// What the connection for receiving says.
pub(crate) fn received(counters: &mut Counters, stats: &Stats) {
    for stat in stats.values().filter(|it| it.what == "inbound-rtp") {
        counters.received += many(stat.packets_received);
        counters.lost += many(stat.packets_lost);
    }
}

/// Everything about what is sent.
pub(crate) fn report_sent(stats: &Stats, names: &HashMap<String, Source>) -> Report {
    let mut streams: Vec<Stream> = of_kind(stats, "outbound-rtp")
        .filter(|it| it.active != Some(false))
        .filter_map(|it| {
            Some(Stream {
                ssrc: it.ssrc?,
                user_id: None,
                source: it.source(names)?,
                codec: codec(stats, it),
                bytes: many(it.bytes_sent),
                received: 0,
                lost: 0,
                jitter_ms: None,
                pictures: it.is_video().then(|| encoded(it)),
            })
        })
        .collect();
    streams.sort_by_key(|it| it.ssrc);
    Report {
        way: way(stats),
        streams,
    }
}

/// Adds everything about what is received.
pub(crate) fn add_received(report: &mut Report, stats: &Stats, names: &HashMap<String, Remote>) {
    let mut streams: Vec<Stream> = of_kind(stats, "inbound-rtp")
        .filter_map(|it| {
            let Remote { user_id, source } = it.source(names)?;
            Some(Stream {
                ssrc: it.ssrc?,
                user_id: Some(user_id),
                source,
                codec: codec(stats, it),
                bytes: many(it.bytes_received),
                received: many(it.packets_received),
                lost: many(it.packets_lost),
                jitter_ms: it.jitter.map(|jitter| whole(jitter * 1000.0)),
                pictures: it.is_video().then(|| decoded(it)),
            })
        })
        .collect();
    streams.sort_by_key(|it| it.ssrc);
    report.streams.append(&mut streams);
    if report.way == Way::default() {
        report.way = way(stats);
    }
}

fn of_kind<'a>(stats: &'a Stats, kind: &'a str) -> impl Iterator<Item = &'a Stat> {
    stats.values().filter(move |it| it.what == kind)
}

fn encoded(stat: &Stat) -> Pictures {
    Pictures {
        width: whole(stat.frame_width),
        height: whole(stat.frame_height),
        count: whole(stat.frames_encoded),
        seconds: stat.total_encode_time,
        codec_name: named(stat.encoder_implementation.as_ref()),
        is_efficient: stat.power_efficient_encoder,
        quantizers: many(stat.qp_sum),
        nacks: whole(stat.nack_count),
        plis: whole(stat.pli_count),
        held_back: match stat.quality_limitation_reason.as_deref() {
            None | Some("none") => None,
            Some("cpu") => Some(HeldBack::Cpu),
            Some("bandwidth") => Some(HeldBack::Bandwidth),
            Some(_) => Some(HeldBack::Other),
        },
        ..Pictures::default()
    }
}

fn decoded(stat: &Stat) -> Pictures {
    Pictures {
        width: whole(stat.frame_width),
        height: whole(stat.frame_height),
        count: whole(stat.frames_decoded),
        seconds: stat.total_decode_time,
        codec_name: named(stat.decoder_implementation.as_ref()),
        is_efficient: stat.power_efficient_decoder,
        quantizers: many(stat.qp_sum),
        nacks: whole(stat.nack_count),
        plis: whole(stat.pli_count),
        freezes: whole(stat.freeze_count),
        dropped: whole(stat.frames_dropped),
        held_back: None,
    }
}

fn named(name: Option<&String>) -> Option<String> {
    name.filter(|name| !name.is_empty()).cloned()
}

/// What comes after the kind: `H264` of `video/H264`.
fn codec(stats: &Stats, stream: &Stat) -> Option<String> {
    let codec = stats.get(stream.codec_id.as_ref()?)?.mime_type.as_ref()?;
    codec.rsplit('/').next().map(str::to_owned)
}

/// The way packets take at the moment.
fn way(stats: &Stats) -> Way {
    let Some(pair) = pair(stats) else {
        return Way::default();
    };
    let here = stats.get(&pair.local_candidate_id);
    let there = stats.get(&pair.remote_candidate_id);
    // Only the end on this side knows that a relay is in between, and how it is reached.
    let relay = here.filter(|it| it.candidate_type.as_deref() == Some("relay"));
    let near = relay.or(there);
    Way {
        round_trip_ms: pair.round_trip_ms(),
        address: there.and_then(|it| named(it.address.as_ref())),
        protocol: relay
            .and_then(|it| named(it.relay_protocol.as_ref()))
            .or_else(|| near.and_then(|it| named(it.protocol.as_ref()))),
        kind: near.and_then(|it| named(it.candidate_type.as_ref())),
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a time or a count, which a cast keeps in range"
)]
fn whole(value: f64) -> u32 {
    value.round() as u32
}

/// A browser counts what comes twice as less than nothing.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a count, which a cast keeps in range"
)]
fn many(value: f64) -> u64 {
    value as u64
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const BOB: UserId = UserId::new(2);

    fn stats() -> Stats {
        serde_json::from_value(json!({
            "P1": { "type": "candidate-pair", "nominated": true, "state": "succeeded",
                "responsesReceived": 4, "currentRoundTripTime": 0.0214,
                "availableOutgoingBitrate": 2_500_400, "localCandidateId": "L", "remoteCandidateId": "R" },
            "P2": { "type": "candidate-pair", "nominated": false, "currentRoundTripTime": 9 },
            "L": { "type": "local-candidate", "candidateType": "host", "protocol": "udp" },
            "R": { "type": "remote-candidate", "candidateType": "host", "protocol": "udp", "address": "192.0.2.1" },
            "C": { "type": "codec", "mimeType": "video/VP8" },
            "O1": { "type": "outbound-rtp", "kind": "video", "mid": "1", "ssrc": 7, "codecId": "C",
                "bytesSent": 1000, "framesEncoded": 30, "totalEncodeTime": 0.25, "frameWidth": 1280, "frameHeight": 720,
                "qualityLimitationReason": "cpu", "active": true },
            "O2": { "type": "outbound-rtp", "kind": "video", "mid": "1", "ssrc": 6, "bytesSent": 500,
                "framesEncoded": 30, "totalEncodeTime": 0.05, "qualityLimitationReason": "none", "active": false },
            "O3": { "type": "outbound-rtp", "kind": "audio", "mid": "0", "ssrc": 5, "bytesSent": 80 },
            "M": { "type": "remote-inbound-rtp", "kind": "audio", "fractionLost": 0.05, "roundTripTimeMeasurements": 2 },
            "I": { "type": "inbound-rtp", "kind": "audio", "mid": "3", "ssrc": 9, "packetsReceived": 100,
                "packetsLost": -2, "jitter": 0.004 },
        }))
        .unwrap()
    }

    fn names() -> HashMap<String, Source> {
        [("0", Source::Microphone), ("1", Source::Screen)]
            .map(|(mid, source)| (mid.to_owned(), source))
            .into()
    }

    #[test]
    fn what_matters_for_a_call_is_counted() {
        let mut counters = Counters::default();
        sent(&mut counters, &stats(), &names());
        received(&mut counters, &stats());

        assert_eq!(
            counters,
            Counters {
                round_trip_ms: Some(21),
                received: 100,
                lost: 0,
                sent_lost_percent: Some(5.0),
                upload_kbps: Some(2500),
                picture_bytes: 1500,
                is_share_overloaded: Some(true),
                share_pictures: 60,
                share_encode_ms: 300,
                share_given: 0,
                share_shown: 30,
            }
        );
    }

    #[test]
    fn a_report_has_every_stream_that_runs() {
        let mut report = report_sent(&stats(), &names());
        let bob = Remote {
            user_id: BOB,
            source: Source::Microphone,
        };
        add_received(&mut report, &stats(), &[("3".to_owned(), bob)].into());

        let ssrcs: Vec<_> = report.streams.iter().map(|it| it.ssrc).collect();
        assert_eq!(ssrcs, [5, 7, 9]);
        let screen = &report.streams[1];
        assert_eq!(screen.codec.as_deref(), Some("VP8"));
        assert_eq!(
            screen.pictures.as_ref().unwrap().held_back,
            Some(HeldBack::Cpu)
        );
        assert_eq!(report.streams[2].user_id, Some(BOB));
        assert_eq!(report.way.address.as_deref(), Some("192.0.2.1"));
        assert_eq!(report.way.kind.as_deref(), Some("host"));
    }

    #[test]
    fn nothing_is_known_before_anything_was_counted() {
        let mut counters = Counters::default();
        sent(&mut counters, &Stats::new(), &names());

        assert_eq!(counters, Counters::default());
        assert_eq!(report_sent(&Stats::new(), &names()), Report::default());
    }
}
