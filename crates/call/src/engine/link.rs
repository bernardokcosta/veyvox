//! The two connections of a call and what goes over them.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use veyvox_domain::ids::UserId;
use veyvox_protocol::media::{Direction, MediaRequest, Source};

/// One start of the media of a call.
pub type Link = u32;

/// How pictures are encoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[expect(missing_docs, reason = "the names say it")]
pub enum Codec {
    Vp8,
    Vp9,
    H264,
    Av1,
    H265,
}

/// What gives way first when there is not room for everything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Keep {
    /// A bit of both.
    #[default]
    Balanced,
    /// The size, for text.
    Size,
    /// The pictures per second.
    Rate,
}

/// One of the pictures, or the one sound, that are sent at once.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Layer {
    /// Bits per second.
    pub max_bitrate: u32,
    /// Pictures per second.
    pub max_framerate: Option<u32>,
    /// How much smaller than what is captured.
    pub scale_down_by: f64,
}

impl Layer {
    /// Sound of a quality.
    #[must_use]
    pub const fn sound(max_bitrate: u32) -> Self {
        Self {
            max_bitrate,
            max_framerate: None,
            scale_down_by: 1.0,
        }
    }
}

/// How something is sent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Outgoing {
    /// Smallest first.
    pub layers: Vec<Layer>,
    /// The longer side of each picture, in the same order. Empty for sound.
    pub sizes: Vec<u32>,
    /// Only for pictures.
    pub codec: Option<Codec>,
    /// Only for sound: whether it has two channels.
    pub is_stereo: bool,
    /// What gives way first.
    pub keep: Keep,
}

/// How a connection does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[expect(missing_docs, reason = "the names of WebRTC")]
pub enum ConnectionState {
    #[default]
    New,
    Connecting,
    Connected,
    Disconnected,
    Failed,
    Closed,
}

/// What the engine is told about connections and what goes over them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum LinkOrder {
    /// Prepares both connections. The answer is [`LinkNews::Opened`].
    Open {
        /// `RtpCapabilities` of the server.
        capabilities: Value,
        /// `TransportOptions` of the connection for what is sent.
        send: Value,
        /// The same for what is received.
        receive: Value,
    },
    /// Ends both, and everything on them.
    Close,
    /// The answer to a [`LinkNews::Ask`].
    Answer {
        /// The number of the question.
        ticket: u32,
        /// `null` where there is nothing to say but yes.
        data: Value,
    },
    /// There is no answer to a [`LinkNews::Ask`], or it is no.
    NoAnswer {
        /// The number of the question.
        ticket: u32,
    },
    /// Finds a new way to the server. The answer is [`LinkNews::Restarted`].
    Restart {
        /// For which connection.
        direction: Direction,
        /// `IceParameters`.
        ice_parameters: Value,
    },
    /// Sends something, instead of what was sent as this source before. The answer is
    /// [`LinkNews::Sent`] or [`LinkNews::NotSent`].
    Send {
        /// What.
        source: Source,
        /// The number of this order.
        turn: u32,
        /// How.
        outgoing: Outgoing,
    },
    /// Changes how something is encoded, without anything new for the others.
    Tune {
        /// What.
        source: Source,
        /// As many layers as it is sent with.
        layers: Vec<Layer>,
        /// The largest of them that is encoded. `None` for none.
        largest: Option<u8>,
        /// What gives way first.
        keep: Keep,
    },
    /// Sends something no more.
    Stop {
        /// What.
        source: Source,
    },
    /// Takes what the server sends. The answer is [`LinkNews::Received`].
    Receive {
        /// The track, by the id the server gave it.
        track: String,
        /// Whose it is.
        user_id: UserId,
        /// What it is.
        source: Source,
        /// The id of what is received.
        id: String,
        /// `RtpParameters`.
        rtp_parameters: Value,
    },
    /// Takes it no more.
    Forget {
        /// The track.
        track: String,
    },
}

/// What the engine says about connections.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum LinkNews {
    /// The connections can be used.
    Opened {
        /// `RtpCapabilities`: what the engine can play.
        capabilities: Value,
        /// What it can send pictures with, and the server takes.
        sends: Vec<Codec>,
    },
    /// They cannot.
    NotOpened {
        /// Why, for a log.
        error: String,
    },
    /// The engine needs something of the server to go on.
    Ask {
        /// The number of the question.
        ticket: u32,
        /// The question.
        request: MediaRequest,
    },
    /// How a connection does now.
    State {
        /// Which.
        direction: Direction,
        /// How.
        state: ConnectionState,
    },
    /// The way to the server is being looked for anew.
    Restarted {
        /// For which connection.
        direction: Direction,
        /// Whether it could begin.
        is_begun: bool,
    },
    /// Something is sent now.
    Sent {
        /// What.
        source: Source,
        /// The number of the order.
        turn: u32,
    },
    /// It cannot be sent.
    NotSent {
        /// What.
        source: Source,
        /// The number of the order.
        turn: u32,
        /// Why, for a log.
        error: String,
    },
    /// Something that others send can be played.
    Received {
        /// The track.
        track: String,
    },
    /// It cannot.
    NotReceived {
        /// The track.
        track: String,
        /// Why, for a log.
        error: String,
    },
}
