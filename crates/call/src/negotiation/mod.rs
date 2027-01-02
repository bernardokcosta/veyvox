//! How this end and the server agree on what goes over a connection.
//!
//! WebRTC speaks SDP, mediasoup does not. This reads what WebRTC says, tells the server what
//! it has to know, and writes down what the server would have answered. It follows
//! `mediasoup-client`, which other clients use, and knows nothing of who runs WebRTC: a
//! browser, or the engine of an app.

mod h264;
mod local;
mod remote;
mod rtp;
mod shared;
#[cfg(test)]
mod tests;

use std::fmt;

pub use self::{
    local::{Abilities, capabilities, dtls_parameters},
    rtp::{
        Again, Capabilities, CodecCapability, CodecParameters, DtlsParameters, Encoding, Extension,
        ExtensionCapability, ExtensionDirection, Feedback, Fingerprint, IceCandidate,
        IceParameters, Kind, Parameters, Rtcp, TransportOptions,
    },
};
use self::{
    remote::{Remote, Track},
    shared::{Shared, SharedCodec},
};
use crate::engine::{Codec, Layer, Outgoing};
use veyvox_protocol::media::Source;

/// How each of several forms is layered in time. All have to be the same.
const LAYERED_MODE: &str = "L1T3";
/// What pictures begin with, so that the first seconds are not a blur, in kbit/s.
const START_KBPS: u32 = 1_000;

/// Why something cannot be sent or received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NegotiationError {
    /// This end and the server cannot do the same.
    NothingShared,
    /// WebRTC did not write what is expected.
    Unreadable(&'static str),
}

impl fmt::Display for NegotiationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NothingShared => {
                formatter.write_str("this computer and the server have no codec in common")
            }
            Self::Unreadable(part) => write!(formatter, "the offer of WebRTC has no {part}"),
        }
    }
}

impl std::error::Error for NegotiationError {}

/// What this end can get of what the server has.
#[must_use]
pub fn receivable(own: &Capabilities, server: &Capabilities) -> Capabilities {
    Shared::of(own, server).receivable()
}

/// What this end can send pictures with and the server takes.
#[must_use]
pub fn sendable(own: &Capabilities, server: &Capabilities) -> Vec<Codec> {
    let shared = Shared::of(own, server).codecs;
    let has = |codec: &Codec| {
        let name = codec.mime_type();
        shared
            .iter()
            .any(|one| one.own.mime_type.eq_ignore_ascii_case(name))
    };
    Codec::ALL.into_iter().filter(has).collect()
}

/// The name of one of several forms, from the smallest.
#[must_use]
pub fn form_name(index: usize) -> String {
    format!("r{index}")
}

impl Codec {
    const ALL: [Self; 5] = [Self::Vp8, Self::Vp9, Self::H264, Self::Av1, Self::H265];

    const fn mime_type(self) -> &'static str {
        match self {
            Self::Vp8 => "video/vp8",
            Self::Vp9 => "video/vp9",
            Self::H264 => "video/h264",
            Self::Av1 => "video/av1",
            Self::H265 => "video/h265",
        }
    }
}

/// The connection for what is sent. WebRTC offers, the server answers.
#[derive(Debug, Clone)]
pub struct Sending {
    server: Capabilities,
    remote: Remote,
}

impl Sending {
    /// Nothing is sent yet.
    #[must_use]
    pub const fn new(options: TransportOptions, server: Capabilities) -> Self {
        Self {
            server,
            remote: Remote::new(options),
        }
    }

    /// Something new is in the offer, with this mid. Says how it is sent, for the server;
    /// [`Self::answer`] has it then.
    ///
    /// # Errors
    ///
    /// If it cannot be sent.
    pub fn add(
        &mut self,
        offer: &str,
        mid: &str,
        outgoing: &Outgoing,
    ) -> Result<Parameters, NegotiationError> {
        let sections = local::sections(offer);
        let place = sections
            .iter()
            .position(|section| section.mid() == Some(mid))
            .ok_or(NegotiationError::Unreadable("such track"))?;
        let section = &sections[place];
        let kind = section
            .kind()
            .ok_or(NegotiationError::Unreadable("kind of track"))?;

        let shared = Shared::of(&capabilities(offer), &self.server);
        let codec = choose(&shared, kind, outgoing.codec).ok_or(NegotiationError::NothingShared)?;
        let (mut own, mut other) = shared.sending(codec);
        for (codec, answered) in own.codecs.iter_mut().zip(&mut other.codecs) {
            settle(codec, answered, outgoing);
        }

        own.mid = Some(mid.to_owned());
        own.rtcp.cname = section.cname().map(str::to_owned);
        own.rtcp.reduced_size = Some(true);
        let rids = section.send_rids();
        own.encodings = if rids.is_empty() {
            let mut encodings = section.encodings();
            if encodings.is_empty() {
                return Err(NegotiationError::Unreadable("number of what is sent"));
            }
            for (encoding, layer) in encodings.iter_mut().zip(&outgoing.layers) {
                encoding.dtx = Some(false);
                encoding.max_bitrate = Some(layer.max_bitrate);
                if own.codecs.len() < 2 {
                    encoding.rtx = None;
                }
            }
            encodings
        } else {
            rids.iter()
                .zip(&outgoing.layers)
                .map(|(rid, layer)| form(rid, layer, outgoing.codec))
                .collect()
        };

        let mut track = Track::new(mid, kind, &other);
        track.rids = rids.into_iter().map(str::to_owned).collect();
        self.remote.set(Some(place), track);
        Ok(own)
    }

    /// Something is not sent any more. Whether its transceiver can end too: the first one
    /// carries the connection.
    pub fn close(&mut self, mid: &str) -> bool {
        self.remote.close(mid)
    }

    /// There is a new way to the server.
    pub fn set_ice(&mut self, parameters: IceParameters) {
        self.remote.set_ice(parameters);
    }

    /// What the server answers to the latest offer.
    #[must_use]
    pub fn answer(&mut self) -> String {
        self.remote.write()
    }
}

/// The codec something is sent with.
fn choose(shared: &Shared, kind: Kind, wanted: Option<Codec>) -> Option<&SharedCodec> {
    let found = || shared.codecs.iter().filter(|codec| codec.own.kind == kind);
    let Some(wanted) = wanted else {
        return found().next();
    };

    let fitting = |wanted: Codec| {
        found().filter(move |codec| codec.own.mime_type.eq_ignore_ascii_case(wanted.mime_type()))
    };
    // The best profile is only there where the graphics card makes it. And everybody can VP8,
    // which is better than nothing.
    fitting(wanted)
        .find(|codec| codec.is_high())
        .or_else(|| fitting(wanted).next())
        .or_else(|| fitting(Codec::Vp8).next())
}

/// What this client wants of a codec, in what it says and in what the server answers.
fn settle(own: &mut CodecParameters, answered: &mut CodecParameters, outgoing: &Outgoing) {
    if own.mime_type.eq_ignore_ascii_case("audio/opus") {
        // Lost packets are repaired twice over: the next one carries a coarse copy, and there
        // is usually time to ask again. Silence is sent like speech: leaving it out saves
        // little and clips the first syllable after a pause.
        let both = [
            ("sprop-stereo", "stereo", u32::from(outgoing.is_stereo)),
            ("useinbandfec", "useinbandfec", 1),
            ("usedtx", "usedtx", 0),
        ];
        for (own_name, other_name, value) in both {
            own.parameters.insert(own_name.to_owned(), value.into());
            answered
                .parameters
                .insert(other_name.to_owned(), value.into());
        }
        if let Some(layer) = outgoing.layers.first() {
            answered
                .parameters
                .insert("maxaveragebitrate".to_owned(), layer.max_bitrate.into());
        }
    } else if own.mime_type.starts_with("video/") && !rtp::is_again(&own.mime_type) {
        answered
            .parameters
            .insert("x-google-start-bitrate".to_owned(), START_KBPS.into());
    }
}

/// How each of several forms of a codec is layered in time, if it is. H.264 and H.265 are not:
/// encoders of graphics cards have no such layers, and WebRTC refuses what they do not have.
#[must_use]
pub fn layered_mode(codec: Option<Codec>) -> Option<&'static str> {
    (!matches!(codec, Some(Codec::H264 | Codec::H265))).then_some(LAYERED_MODE)
}

/// One of several forms, for the server.
fn form(rid: &str, layer: &Layer, codec: Option<Codec>) -> Encoding {
    Encoding {
        rid: Some(rid.to_owned()),
        dtx: Some(false),
        scalability_mode: layered_mode(codec).map(str::to_owned),
        scale_resolution_down_by: Some(layer.scale_down_by),
        max_bitrate: Some(layer.max_bitrate),
        ..Encoding::default()
    }
}

/// The connection for what is received. The server offers, WebRTC answers.
#[derive(Debug, Clone)]
pub struct Receiving {
    remote: Remote,
}

impl Receiving {
    /// Nothing is received yet.
    #[must_use]
    pub const fn new(options: TransportOptions) -> Self {
        Self {
            remote: Remote::new(options),
        }
    }

    /// Something new of this kind comes from the server. Its mid, by which WebRTC tells its track.
    ///
    /// # Errors
    ///
    /// If the server does not say what it is.
    pub fn add(
        &mut self,
        id: &str,
        source: Source,
        parameters: &Parameters,
    ) -> Result<String, NegotiationError> {
        let kind = parameters.kind().ok_or(NegotiationError::NothingShared)?;
        let mid = parameters
            .mid
            .clone()
            .ok_or(NegotiationError::Unreadable("mid"))?;

        let mut track = Track::new(&mid, kind, parameters);
        track.origin = Some(origin(id, source, parameters));
        self.remote.set(self.remote.free_place(kind), track);
        Ok(mid)
    }

    /// Something does not come any more.
    pub fn close(&mut self, mid: &str) {
        self.remote.close(mid);
    }

    /// There is a new way to the server.
    pub fn set_ice(&mut self, parameters: IceParameters) {
        self.remote.set_ice(parameters);
    }

    /// Whether there is anything to agree on.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.remote.is_empty()
    }

    /// WebRTC took the last offer and answered it. Only then can the places of what does not
    /// come any more be used again.
    pub fn agreed(&mut self) {
        self.remote.agreed();
    }

    /// What the server offers now.
    #[must_use]
    pub fn offer(&mut self) -> String {
        self.remote.write()
    }

    /// The answer of WebRTC, which leaves out that sound may have two channels.
    #[must_use]
    pub fn fit(&self, answer: &str) -> String {
        let sections = local::sections(answer);
        let mut text = answer.to_owned();
        for section in sections {
            let Some(track) = section
                .mid()
                .and_then(|mid| self.remote.track(mid))
                .filter(|track| track.kind == Kind::Audio)
            else {
                continue;
            };
            for codec in &track.codecs {
                let is_stereo = codec
                    .parameters
                    .get("sprop-stereo")
                    .is_some_and(|value| rtp::text_of(value) == "1");
                if is_stereo {
                    text = with_stereo(&text, &track.mid, codec.payload_type);
                }
            }
        }
        text
    }
}

/// What is played at the same time as what. WebRTC holds the pictures of a group to the first
/// sound in it: with everything of a person in one, a shared screen followed the microphone and
/// not what is heard on it.
const fn together(source: Source) -> &'static str {
    match source {
        Source::Microphone | Source::Camera => "person",
        Source::Screen | Source::ScreenAudio => "screen",
    }
}

/// Whose a track is, and by which numbers it comes.
fn origin(id: &str, source: Source, parameters: &Parameters) -> String {
    use std::fmt::Write as _;

    let name = parameters.rtcp.cname.as_deref().unwrap_or("-");
    let mut text = format!("a=msid:{name}-{} {id}\r\n", together(source));
    let encoding = parameters.encodings.first();
    let (first, again) = (
        encoding.and_then(|encoding| encoding.ssrc),
        encoding.and_then(|encoding| encoding.rtx),
    );
    if let (Some(first), Some(again)) = (first, again) {
        let _ = write!(text, "a=ssrc-group:FID {first} {}\r\n", again.ssrc);
    }
    for ssrc in first.into_iter().chain(again.map(|again| again.ssrc)) {
        let _ = write!(text, "a=ssrc:{ssrc} cname:{name}\r\n");
    }
    text
}

/// Says in one track of an SDP that its sound may have two channels.
fn with_stereo(sdp: &str, mid: &str, number: u8) -> String {
    let (start, map) = (format!("a=fmtp:{number} "), format!("a=rtpmap:{number} "));
    let mut lines: Vec<String> = Vec::new();
    for part in local::split(sdp) {
        let is_wanted = part
            .iter()
            .any(|line| line.strip_prefix("a=mid:") == Some(mid));
        let has_settings = part.iter().any(|line| line.starts_with(&start));

        for line in part {
            lines.push(line.to_owned());
            let Some(last) = lines.last_mut().filter(|_| is_wanted) else {
                continue;
            };
            if last.starts_with(&start) && !last.contains(";stereo=") {
                last.push_str(";stereo=1");
            } else if last.starts_with(&map) && !has_settings {
                lines.push(format!("{start}stereo=1"));
            }
        }
    }

    lines.push(String::new());
    lines.join("\r\n")
}
