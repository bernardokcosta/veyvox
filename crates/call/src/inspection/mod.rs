//! What the numbers of a call mean: speeds and shares of what was counted since the last
//! look, and whether they are good.

mod recording;

use std::{collections::HashMap, time::Duration};

pub use recording::Recording;
use serde::Serialize;
use veyvox_domain::ids::UserId;
use veyvox_protocol::media::Source;

use crate::engine::{HeldBack, Pictures, Report, Stream, Way};

/// Everything that is shown of the connections of a call.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Inspection {
    /// The way to the server.
    pub way: Way,
    /// How many packets did not arrive since the last look, in percent.
    pub lost_percent: Option<f64>,
    /// How unevenly voices arrive, in milliseconds.
    pub jitter_ms: Option<u32>,
    /// What is sent and received, without what is paused.
    pub streams: Vec<Flow>,
}

/// How one stream does.
#[derive(Debug, Clone, PartialEq)]
pub struct Flow {
    /// Tells it from the others.
    pub ssrc: u32,
    /// Who sends it. `None` for this client.
    pub user_id: Option<UserId>,
    /// What it is.
    pub source: Source,
    /// Such as `opus` or `H264`.
    pub codec: Option<String>,
    /// How much goes over it.
    pub kbps: f64,
    /// How much does not arrive, in percent.
    pub lost_percent: Option<f64>,
    /// How unevenly it arrives, in milliseconds.
    pub jitter_ms: Option<u32>,
    /// Only for pictures.
    pub pictures: Option<Film>,
}

/// How a stream of pictures does. The counts are those since the last look.
#[derive(Debug, Clone, Default, PartialEq)]
#[expect(missing_docs, reason = "the names say it")]
pub struct Film {
    pub size: Option<(u32, u32)>,
    /// Pictures per second.
    pub rate: Option<u32>,
    /// How long one takes to encode or decode, in milliseconds.
    pub codec_ms: Option<f64>,
    pub codec_name: Option<String>,
    pub runs_on: Processor,
    pub quantizers: Option<u64>,
    pub nacks: Option<u32>,
    pub plis: Option<u32>,
    pub freezes: Option<u32>,
    pub dropped: Option<u32>,
    pub held_back: Option<HeldBack>,
}

/// What encodes or decodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Processor {
    /// The graphics card.
    Hardware,
    /// The processor.
    Software,
    /// Nobody says it.
    #[default]
    Unknown,
}

/// Whether a number is fine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(missing_docs, reason = "the names say it")]
pub enum Band {
    Good,
    Fair,
    Bad,
}

impl Band {
    fn of(value: f64, fair_above: f64, bad_above: f64) -> Self {
        if value <= fair_above {
            Self::Good
        } else if value <= bad_above {
            Self::Fair
        } else {
            Self::Bad
        }
    }

    /// How a time to the server and back is, in milliseconds.
    #[must_use]
    pub fn of_round_trip(ms: u32) -> Self {
        Self::of(ms.into(), 80.0, 200.0)
    }

    /// How much is lost, in percent.
    #[must_use]
    pub fn of_loss(percent: f64) -> Self {
        Self::of(percent, 1.0, 5.0)
    }

    /// How unevenly packets arrive, in milliseconds.
    #[must_use]
    pub fn of_jitter(ms: u32) -> Self {
        Self::of(ms.into(), 30.0, 80.0)
    }
}

impl Flow {
    /// How many pixels a picture has.
    fn area(&self) -> u64 {
        let size = self.pictures.as_ref().and_then(|film| film.size);
        size.map_or(0, |(width, height)| u64::from(width) * u64::from(height))
    }

    /// Whether so much of a share is wrong that it is seen: a single freeze comes with
    /// every change of its size, and says nothing.
    #[must_use]
    pub fn is_troubled(&self) -> bool {
        const MOST_FREEZES: u32 = 2;
        let is_bad = |band| band == Band::Bad;
        let freezes = self.pictures.as_ref().and_then(|film| film.freezes);
        self.lost_percent
            .is_some_and(|lost| is_bad(Band::of_loss(lost)))
            || self
                .jitter_ms
                .is_some_and(|jitter| is_bad(Band::of_jitter(jitter)))
            || freezes.is_some_and(|freezes| freezes > MOST_FREEZES)
    }
}

impl Inspection {
    /// The size of a shared screen that stands for it: the largest that flows. `None` as a
    /// user means the own one.
    #[must_use]
    pub fn screen_of(&self, user_id: Option<UserId>) -> Option<&Flow> {
        self.streams
            .iter()
            .filter(|flow| flow.source == Source::Screen && flow.user_id == user_id)
            .max_by_key(|flow| (flow.kbps > 0.0, flow.area()))
    }
}

/// Makes something of the reports of a call, one after the other.
#[derive(Debug, Default)]
pub struct Inspector {
    before: HashMap<u32, (Stream, Duration)>,
}

impl Inspector {
    /// What a report says since the one before.
    pub fn read(&mut self, report: Report, now: Duration) -> Inspection {
        let mut before = std::mem::take(&mut self.before);
        let (mut arrived, mut lost) = (0, 0);
        let mut streams = Vec::with_capacity(report.streams.len());
        for stream in report.streams {
            let known = before.remove(&stream.ssrc);
            if let Some((known, _)) = &known {
                arrived += stream.received.saturating_sub(known.received);
                // Packets that come late or twice take the count back down.
                lost += stream.lost.saturating_sub(known.lost);
            }
            let known = known.map(|(known, at)| (known, now.saturating_sub(at)));
            streams.push(flow(&stream, known.as_ref()));
            self.before.insert(stream.ssrc, (stream, now));
        }
        let voices = streams
            .iter()
            .filter(|flow| flow.user_id.is_some() && flow.pictures.is_none());
        Inspection {
            way: report.way,
            lost_percent: share(lost, arrived),
            jitter_ms: voices.into_iter().find_map(|flow| flow.jitter_ms),
            streams: shown(streams),
        }
    }
}

/// Leaves out what is quiet, and a size that is paused while another one is sent.
fn shown(streams: Vec<Flow>) -> Vec<Flow> {
    let is_sent = |source| {
        streams
            .iter()
            .any(|flow| flow.user_id.is_none() && flow.source == source && flow.kbps > 0.0)
    };
    let busy = [Source::Camera, Source::Screen].map(|source| (source, is_sent(source)));
    let is_paused = |flow: &Flow| {
        flow.user_id.is_none() && busy.contains(&(flow.source, true)) && flow.kbps <= 0.0
    };
    streams
        .into_iter()
        .filter(|flow| flow.kbps > 0.0 || flow.area() > 0)
        .filter(|flow| !is_paused(flow))
        .collect()
}

fn flow(stream: &Stream, before: Option<&(Stream, Duration)>) -> Flow {
    let (kbps, lost_percent) = before.map_or((0.0, None), |(known, passed)| {
        let bits = number(stream.bytes.saturating_sub(known.bytes)) * 8.0;
        let ms = passed.as_secs_f64() * 1000.0;
        let kbps = if ms > 0.0 { bits / ms } else { 0.0 };
        let arrived = stream.received.saturating_sub(known.received);
        let lost = stream.lost.saturating_sub(known.lost);
        (kbps, share(lost, arrived))
    });
    let known = before.and_then(|(known, passed)| Some((known.pictures.as_ref()?, *passed)));
    Flow {
        ssrc: stream.ssrc,
        user_id: stream.user_id,
        source: stream.source,
        codec: stream.codec.clone(),
        kbps,
        lost_percent,
        jitter_ms: stream.jitter_ms,
        pictures: stream.pictures.as_ref().map(|it| film(it, known)),
    }
}

fn film(pictures: &Pictures, before: Option<(&Pictures, Duration)>) -> Film {
    let grown = |count: fn(&Pictures) -> u32| {
        let (known, _) = before?;
        count(pictures).checked_sub(count(known))
    };
    let count = grown(|it| it.count);
    let seconds = before.map(|(known, _)| pictures.seconds - known.seconds);
    let has_size = pictures.width > 0 && pictures.height > 0;
    Film {
        size: has_size.then_some((pictures.width, pictures.height)),
        rate: count.zip(before).and_then(|(count, (_, passed))| {
            let passed = passed.as_secs_f64();
            (passed > 0.0).then(|| rounded(f64::from(count) / passed))
        }),
        codec_ms: count.zip(seconds).and_then(|(count, seconds)| {
            let is_known = count > 0 && seconds >= 0.0;
            is_known.then(|| (seconds / f64::from(count) * 10_000.0).round() / 10.0)
        }),
        codec_name: pictures.codec_name.clone(),
        runs_on: processor(pictures.codec_name.as_deref(), pictures.is_efficient),
        quantizers: before.and_then(|(known, _)| pictures.quantizers.checked_sub(known.quantizers)),
        nacks: grown(|it| it.nacks),
        plis: grown(|it| it.plis),
        freezes: grown(|it| it.freezes),
        dropped: grown(|it| it.dropped),
        held_back: pictures.held_back,
    }
}

/// WebRTC says it of all sizes together, so that a full one on the processor next to a light
/// one on the card would count as on the card. The name of a known library knows better.
fn processor(name: Option<&str>, is_efficient: Option<bool>) -> Processor {
    const ON_THE_PROCESSOR: [&str; 5] = ["openh264", "libvpx", "libaom", "ffmpeg", "dav1d"];
    let name = name.map(|name| full_size(name).to_lowercase());
    let is_known = name.is_some_and(|name| ON_THE_PROCESSOR.iter().any(|it| name.contains(it)));
    match is_efficient {
        _ if is_known => Processor::Software,
        Some(true) => Processor::Hardware,
        Some(false) => Processor::Software,
        None => Processor::Unknown,
    }
}

/// Of several sizes each has its encoder: `SimulcastEncoderAdapter (libvpx, MediaFoundation)`.
/// The largest is the last, and the one that costs.
fn full_size(name: &str) -> &str {
    let sizes = name
        .strip_prefix("SimulcastEncoderAdapter (")
        .and_then(|rest| rest.strip_suffix(')'));
    sizes
        .and_then(|sizes| sizes.rsplit(", ").next())
        .unwrap_or(name)
}

fn share(lost: u64, arrived: u64) -> Option<f64> {
    let all = lost + arrived;
    (all > 0).then(|| number(lost) / number(all) * 100.0)
}

#[expect(
    clippy::cast_precision_loss,
    reason = "it is only shown, and never that large"
)]
const fn number(value: u64) -> f64 {
    value as f64
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a rate, which a cast keeps in range"
)]
fn rounded(value: f64) -> u32 {
    value.round() as u32
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const BOB: UserId = UserId::new(2);
    const SECOND: Duration = Duration::from_secs(1);

    fn stream(ssrc: u32, user_id: Option<UserId>, source: Source, bytes: u64) -> Stream {
        Stream {
            ssrc,
            user_id,
            source,
            codec: None,
            bytes,
            received: 0,
            lost: 0,
            jitter_ms: None,
            pictures: None,
        }
    }

    fn screen(ssrc: u32, height: u32, bytes: u64, count: u32) -> Stream {
        Stream {
            pictures: Some(Pictures {
                width: height * 16 / 9,
                height,
                count,
                seconds: f64::from(count) * 0.004,
                ..Pictures::default()
            }),
            ..stream(ssrc, None, Source::Screen, bytes)
        }
    }

    fn report(streams: Vec<Stream>) -> Report {
        Report {
            streams,
            ..Report::default()
        }
    }

    #[test]
    fn the_first_look_knows_no_speeds() {
        let mut inspector = Inspector::default();

        let seen = inspector.read(report(vec![screen(1, 1080, 500, 10)]), SECOND);

        let film = seen.streams[0].pictures.clone().unwrap();
        assert_eq!(film.size, Some((1920, 1080)));
        assert_eq!(film.rate, None);
        assert_eq!(film.codec_ms, None);
    }

    #[test]
    fn speeds_are_those_since_the_last_look() {
        let mut inspector = Inspector::default();
        inspector.read(report(vec![screen(1, 1080, 0, 10)]), SECOND);

        let seen = inspector.read(report(vec![screen(1, 1080, 1_000_000, 130)]), SECOND * 3);

        let flow = &seen.streams[0];
        assert!((flow.kbps - 4000.0).abs() < 0.001);
        let film = flow.pictures.as_ref().unwrap();
        assert_eq!(film.rate, Some(60));
        assert_eq!(film.codec_ms, Some(4.0));
    }

    #[test]
    fn a_loss_that_ended_is_not_shown_for_ever() {
        let voice = |received, lost| Stream {
            received,
            lost,
            jitter_ms: Some(7),
            ..stream(1, Some(BOB), Source::Microphone, received * 100)
        };
        let mut inspector = Inspector::default();
        inspector.read(report(vec![voice(0, 0)]), SECOND);

        let bad = inspector.read(report(vec![voice(90, 10)]), SECOND * 2);
        let good = inspector.read(report(vec![voice(190, 9)]), SECOND * 3);

        assert_eq!(bad.lost_percent, Some(10.0));
        assert_eq!(bad.jitter_ms, Some(7));
        assert_eq!(good.lost_percent, Some(0.0));
    }

    #[test]
    fn a_size_that_is_paused_is_left_out_while_another_is_sent() {
        let mut inspector = Inspector::default();
        let both = |full| report(vec![screen(1, 540, 100, 10), screen(2, 1080, full, 10)]);
        let first = inspector.read(both(0), SECOND);
        assert_eq!(first.streams.len(), 2, "both could be the one that is sent");

        let seen = inspector.read(both(9_000), SECOND * 2);

        assert_eq!(seen.streams.len(), 1);
        assert_eq!(seen.screen_of(None).unwrap().ssrc, 2);
    }

    #[test]
    fn a_share_is_judged_by_the_largest_that_flows() {
        let mut inspector = Inspector::default();
        let both = |light| report(vec![screen(1, 540, light, 10), screen(2, 1080, 100, 10)]);
        inspector.read(both(0), SECOND);

        let seen = inspector.read(both(9_000), SECOND * 2);

        assert_eq!(seen.screen_of(None).unwrap().ssrc, 1);
        assert_eq!(seen.screen_of(Some(BOB)), None);
    }

    #[rstest]
    #[case::the_card(Some("MediaFoundation"), Some(true), Processor::Hardware)]
    #[case::a_library(Some("libvpx"), Some(true), Processor::Software)]
    #[case::the_full_size_on_the_processor(
        Some("SimulcastEncoderAdapter (MediaFoundation, OpenH264)"),
        Some(true),
        Processor::Software
    )]
    #[case::the_light_size_on_the_processor(
        Some("SimulcastEncoderAdapter (OpenH264, MediaFoundation)"),
        Some(true),
        Processor::Hardware
    )]
    #[case::nobody_says_it(None, None, Processor::Unknown)]
    fn it_is_known_what_encodes(
        #[case] name: Option<&str>,
        #[case] is_efficient: Option<bool>,
        #[case] expected: Processor,
    ) {
        assert_eq!(processor(name, is_efficient), expected);
    }

    #[rstest]
    #[case(80, Band::Good)]
    #[case(81, Band::Fair)]
    #[case(200, Band::Fair)]
    #[case(201, Band::Bad)]
    fn a_limit_belongs_to_the_better_band(#[case] ms: u32, #[case] expected: Band) {
        assert_eq!(Band::of_round_trip(ms), expected);
    }

    #[test]
    fn one_freeze_is_no_trouble() {
        let with = |freezes| Flow {
            pictures: Some(Film {
                freezes: Some(freezes),
                ..Film::default()
            }),
            ..flow(&stream(1, Some(BOB), Source::Screen, 0), None)
        };

        assert!(!with(1).is_troubled());
        assert!(with(3).is_troubled());
    }
}
