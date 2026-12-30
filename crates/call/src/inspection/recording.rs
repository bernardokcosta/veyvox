//! What the connections of a call did over time, for somebody to send to whoever helps them.

use std::{collections::BTreeMap, time::Duration};

use serde::Serialize;
use veyvox_domain::ids::UserId;
use veyvox_protocol::media::Source;

use super::{Flow, Inspection, Processor};
use crate::{engine::HeldBack, quality::ScreenChoice};

/// An hour, as a report comes every second.
const MOST_SAMPLES: u32 = 3_600;

const NETWORK_COLUMNS: [&str; 4] = ["second", "pingMs", "packetLossPercent", "jitterMs"];
const STREAM_COLUMNS: [&str; 12] = [
    "second",
    "width",
    "height",
    "fps",
    "kbps",
    "codecMs",
    "limitedBy",
    "fpsCap",
    "droppedFrames",
    "freezes",
    "packetLossPercent",
    "jitterMs",
];

/// What each number is stands in [`NETWORK_COLUMNS`].
#[derive(Debug, Clone, PartialEq, Serialize)]
struct NetworkRow(u64, Option<u32>, Option<f64>, Option<u32>);

/// What each number is stands in [`STREAM_COLUMNS`].
#[derive(Debug, Clone, PartialEq, Serialize)]
struct StreamRow(
    u64,
    Option<u32>,
    Option<u32>,
    Option<u32>,
    f64,
    Option<f64>,
    Option<HeldBack>,
    Option<u32>,
    Option<u32>,
    Option<u32>,
    Option<f64>,
    Option<u32>,
);

/// What encoded or decoded from this second on.
#[derive(Debug, Clone, PartialEq, Serialize)]
struct CodecChange {
    second: u64,
    codec: Option<String>,
    implementation: Option<String>,
    acceleration: Processor,
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Recorded {
    codecs: Vec<CodecChange>,
    rows: Vec<StreamRow>,
}

/// The shared screens of a call and the way to the server, second by second. Nobody's name,
/// id or address is in what is made of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Recording {
    began: Duration,
    /// As text, because rules know no calendar.
    started_at: String,
    samples: u32,
    last: Duration,
    network: Vec<NetworkRow>,
    /// By who shares, `None` for this client.
    streams: BTreeMap<Option<UserId>, Recorded>,
}

impl Recording {
    /// Begins one. `started_at` is the time as in ISO 8601.
    #[must_use]
    pub const fn new(started_at: String, now: Duration) -> Self {
        Self {
            began: now,
            started_at,
            samples: 0,
            last: now,
            network: Vec::new(),
            streams: BTreeMap::new(),
        }
    }

    /// Takes one look at the call. `most_framerate` is what holds back the own share.
    pub fn add(&mut self, seen: &Inspection, most_framerate: Option<u32>, now: Duration) {
        if self.is_full() {
            return;
        }
        self.last = now;
        self.samples += 1;
        let second = self.seconds();
        self.network.push(NetworkRow(
            second,
            seen.way.round_trip_ms,
            seen.lost_percent.map(tenths),
            seen.jitter_ms,
        ));
        let mut who: Vec<Option<UserId>> = seen
            .streams
            .iter()
            .filter(|flow| flow.source == Source::Screen)
            .map(|flow| flow.user_id)
            .collect();
        who.sort_unstable();
        who.dedup();
        for user_id in who {
            if let Some(flow) = seen.screen_of(user_id) {
                let cap = most_framerate.filter(|_| user_id.is_none());
                self.streams
                    .entry(user_id)
                    .or_default()
                    .add(flow, second, cap);
            }
        }
    }

    /// How long it has been going on.
    #[must_use]
    pub fn seconds(&self) -> u64 {
        self.last.saturating_sub(self.began).as_secs()
    }

    /// Whether nothing was seen yet.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.samples == 0
    }

    /// Whether it is as long as one can be.
    #[must_use]
    pub const fn is_full(&self) -> bool {
        self.samples >= MOST_SAMPLES
    }

    /// All of it, as somebody copies it. `program` is what recorded it.
    #[must_use]
    pub fn to_json(&self, requested: ScreenChoice, program: &str) -> String {
        let streams = self.streams.iter().map(|(who, stream)| {
            serde_json::json!({
                "direction": if who.is_none() { "send" } else { "receive" },
                "summary": stream.summary(),
                "codecs": stream.codecs,
                "rows": stream.rows,
            })
        });
        serde_json::json!({
            "format": "veyvox-stream-diagnostics",
            "version": 1,
            "startedAt": self.started_at,
            "samples": self.samples,
            "userAgent": program,
            // Nobody says these. They are filled in by hand when runs are compared.
            "machine": { "gpu": null, "driver": null, "displayHz": null, "game": null },
            "requested": {
                "codec": requested.codec,
                "height": requested.height,
                "fps": requested.fps,
                "mode": requested.mode,
                "customBitrateKbps": requested.custom_bitrate_kbps,
                "forceSdr": requested.force_sdr,
            },
            "networkColumns": NETWORK_COLUMNS,
            "network": self.network,
            "streamColumns": STREAM_COLUMNS,
            "streams": streams.collect::<Vec<_>>(),
        })
        .to_string()
    }
}

impl Recorded {
    fn add(&mut self, flow: &Flow, second: u64, most_framerate: Option<u32>) {
        let film = flow.pictures.clone().unwrap_or_default();
        let is_same = self.codecs.last().is_some_and(|last| {
            last.codec == flow.codec
                && last.implementation == film.codec_name
                && last.acceleration == film.runs_on
        });
        if !is_same {
            self.codecs.push(CodecChange {
                second,
                codec: flow.codec.clone(),
                implementation: film.codec_name,
                acceleration: film.runs_on,
            });
        }
        self.rows.push(StreamRow(
            second,
            film.size.map(|(width, _)| width),
            film.size.map(|(_, height)| height),
            film.rate,
            flow.kbps.round(),
            film.codec_ms,
            film.held_back,
            most_framerate,
            film.dropped,
            film.freezes,
            flow.lost_percent.map(tenths),
            flow.jitter_ms,
        ));
    }

    fn summary(&self) -> serde_json::Value {
        let rows = &self.rows;
        let rates = || rows.iter().filter_map(|row| row.3);
        let mut sizes: BTreeMap<String, u32> = BTreeMap::new();
        let mut limits: BTreeMap<String, u32> = BTreeMap::new();
        for row in rows {
            if let (Some(width), Some(height)) = (row.1, row.2) {
                *sizes.entry(format!("{width}x{height}")).or_default() += 1;
            }
            if let Some(why) = row.6 {
                *limits.entry(why.as_str().to_owned()).or_default() += 1;
            }
        }
        serde_json::json!({
            "medianFps": median(rates().map(f64::from)),
            "minimumFps": rates().min(),
            "medianKbps": median(rows.iter().map(|row| row.4)),
            "medianCodecMs": median(rows.iter().filter_map(|row| row.5)),
            "samplesByResolution": sizes,
            "samplesByLimit": limits,
            "droppedFrames": sum(rows.iter().filter_map(|row| row.8)),
            "freezes": sum(rows.iter().filter_map(|row| row.9)),
        })
    }
}

fn tenths(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn median(values: impl Iterator<Item = f64>) -> Option<f64> {
    let mut values: Vec<f64> = values.collect();
    values.sort_by(f64::total_cmp);
    let middle = values.len() / 2;
    let upper = *values.get(middle)?;
    Some(tenths(if values.len() % 2 == 1 {
        upper
    } else {
        f64::midpoint(values[middle - 1], upper)
    }))
}

/// `None` if nobody counted.
fn sum(values: impl Iterator<Item = u32>) -> Option<u64> {
    values.fold(None, |sum, value| Some(sum.unwrap_or(0) + u64::from(value)))
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::{engine::Way, inspection::Film};

    const BOB: UserId = UserId::new(4_242);

    fn screen(user_id: Option<UserId>, rate: u32, codec: &str) -> Flow {
        Flow {
            ssrc: 1,
            user_id,
            source: Source::Screen,
            codec: Some(codec.to_owned()),
            kbps: 4_000.4,
            lost_percent: Some(0.26),
            jitter_ms: None,
            pictures: Some(Film {
                size: Some((1920, 1080)),
                rate: Some(rate),
                freezes: Some(1),
                held_back: Some(HeldBack::Cpu),
                ..Film::default()
            }),
        }
    }

    fn seen(streams: Vec<Flow>) -> Inspection {
        Inspection {
            way: Way {
                round_trip_ms: Some(12),
                address: Some("192.0.2.1".to_owned()),
                ..Way::default()
            },
            streams,
            ..Inspection::default()
        }
    }

    fn read(recording: &Recording) -> Value {
        serde_json::from_str(&recording.to_json(ScreenChoice::default(), "Veyvox")).unwrap()
    }

    #[test]
    fn it_says_what_happened_and_nobodys_name_or_address() {
        let mut recording =
            Recording::new("2026-01-01T00:00:00Z".to_owned(), Duration::from_secs(5));
        for (second, rate) in [(6, 60), (7, 20), (8, 30)] {
            let streams = vec![screen(None, rate, "H264"), screen(Some(BOB), 60, "VP9")];
            recording.add(&seen(streams), Some(30), Duration::from_secs(second));
        }

        let json = read(&recording);

        assert_eq!(recording.seconds(), 3);
        assert_eq!(json["samples"], 3);
        assert_eq!(json["network"][0], serde_json::json!([1, 12, null, null]));
        let own = &json["streams"][0];
        assert_eq!(own["direction"], "send");
        assert_eq!(own["summary"]["medianFps"], 30.0);
        assert_eq!(own["summary"]["minimumFps"], 20);
        assert_eq!(own["summary"]["freezes"], 3);
        assert_eq!(own["summary"]["samplesByResolution"]["1920x1080"], 3);
        assert_eq!(own["summary"]["samplesByLimit"]["cpu"], 3);
        assert_eq!(
            own["rows"][0],
            serde_json::json!([
                1, 1920, 1080, 60, 4000.0, null, "cpu", 30, null, 1, 0.3, null
            ])
        );
        assert_eq!(json["streams"][1]["direction"], "receive");
        assert_eq!(json["streams"][1]["rows"][0][7], Value::Null);
        let text = json.to_string();
        assert!(!text.contains("4242") && !text.contains("192.0.2.1"));
    }

    #[test]
    fn a_codec_is_noted_when_it_changes() {
        let mut recording = Recording::new(String::new(), Duration::ZERO);
        for (second, codec) in [(1, "H264"), (2, "H264"), (3, "VP8")] {
            let streams = vec![screen(None, 60, codec)];
            recording.add(&seen(streams), None, Duration::from_secs(second));
        }

        let json = read(&recording);

        let codecs = json["streams"][0]["codecs"].as_array().unwrap();
        assert_eq!(codecs.len(), 2);
        assert_eq!(codecs[1]["second"], 3);
        assert_eq!(codecs[1]["acceleration"], "unknown");
    }

    #[test]
    fn it_ends_after_an_hour() {
        let mut recording = Recording::new(String::new(), Duration::ZERO);
        for second in 0..4_000 {
            recording.add(&seen(Vec::new()), None, Duration::from_secs(second));
        }

        assert!(recording.is_full());
        assert_eq!(read(&recording)["samples"], MOST_SAMPLES);
    }
}
