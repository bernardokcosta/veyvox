//! Everything there is to know about the connections of a call, for whoever looks into why
//! it sounds or looks bad.

use serde::{Deserialize, Serialize};
use veyvox_domain::ids::UserId;
use veyvox_protocol::media::Source;

/// The connections and all that goes over them. Numbers that count up do so for as long as
/// a stream lasts.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// The way to the server.
    pub way: Way,
    /// Everything that is sent and received.
    pub streams: Vec<Stream>,
}

/// How packets get to the server.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Way {
    /// There and back, in milliseconds.
    pub round_trip_ms: Option<u32>,
    /// Where the server is.
    pub address: Option<String>,
    /// `udp`, `tcp`, or through a relay also `tls`.
    pub protocol: Option<String>,
    /// `relay` if there is one in between, else what the address of the server is.
    pub kind: Option<String>,
}

/// One size of something that is sent or received.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stream {
    /// Tells it from the others.
    pub ssrc: u32,
    /// Who sends it. `None` for this client.
    pub user_id: Option<UserId>,
    /// What it is.
    pub source: Source,
    /// Such as `opus` or `H264`.
    pub codec: Option<String>,
    /// Bytes that were sent or arrived.
    pub bytes: u64,
    /// Packets that arrived, if it is received.
    pub received: u64,
    /// Packets that did not.
    pub lost: u64,
    /// How unevenly they arrive, in milliseconds.
    pub jitter_ms: Option<u32>,
    /// Only for pictures.
    pub pictures: Option<Pictures>,
}

/// What there is to know about a stream of pictures.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct Pictures {
    pub width: u32,
    pub height: u32,
    /// How many were encoded or decoded.
    pub count: u32,
    /// How long that took, in seconds.
    pub seconds: f64,
    /// What does it, such as `libvpx`.
    pub codec_name: Option<String>,
    /// Whether the graphics card does it, as far as WebRTC knows.
    pub is_efficient: Option<bool>,
    /// Added up over all pictures: the higher, the more was left out.
    pub quantizers: u64,
    /// Packets that were asked for again.
    pub nacks: u32,
    /// Whole pictures that were asked for.
    pub plis: u32,
    pub freezes: u32,
    pub dropped: u32,
    /// Why less is sent than was asked for.
    pub held_back: Option<HeldBack>,
}

/// Why pictures are worse than they could be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[expect(missing_docs, reason = "the names say it")]
pub enum HeldBack {
    Cpu,
    Bandwidth,
    Other,
}

impl HeldBack {
    /// As it is written in a recording.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::Bandwidth => "bandwidth",
            Self::Other => "other",
        }
    }
}
