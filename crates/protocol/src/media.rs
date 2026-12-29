//! How sound and pictures get into a call and out of it.
//!
//! The media itself goes over WebRTC between a client and `veyvox-media`. Everything
//! said about it goes over the WebSocket the client has anyway: the server checks
//! whose it is and hands it on. So there is no second connection to sign in to, and
//! a WebSocket that breaks for a moment does not touch the sound.
//!
//! What only the browser and mediasoup read stays the JSON it is.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use veyvox_domain::ids::{ConversationId, UserId};

/// Somebody's place in a call, as long as it lasts. Whoever joins again, or goes on
/// from another device, gets a new one, so that nothing late reaches the wrong one.
pub type Peer = u64;

/// What a track shows or sounds like.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
#[expect(missing_docs, reason = "the names say it")]
pub enum Source {
    Microphone,
    Camera,
    Screen,
    ScreenAudio,
}

impl Source {
    /// Whether it is heard, not seen.
    #[must_use]
    pub const fn is_audio(self) -> bool {
        matches!(self, Self::Microphone | Self::ScreenAudio)
    }
}

/// One of the two connections of a client: what it sends goes over one, what it
/// gets over the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
#[expect(missing_docs, reason = "the names say it")]
pub enum Direction {
    Send,
    Receive,
}

/// What a client asks about its media. Each gets one [`MediaEvent::Answer`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum MediaRequest {
    /// What the client can play. From then on it gets everybody's sound.
    Listen {
        /// `RtpCapabilities` of mediasoup-client.
        #[cfg_attr(feature = "typescript", ts(type = "unknown"))]
        rtp_capabilities: Value,
    },
    /// Finishes one of the connections.
    Connect {
        /// Which.
        direction: Direction,
        /// `DtlsParameters`.
        #[cfg_attr(feature = "typescript", ts(type = "unknown"))]
        dtls_parameters: Value,
    },
    /// The network of the client changed or broke: asks for new `IceParameters`.
    Restart {
        /// Of which connection.
        direction: Direction,
    },
    /// Starts to send something. The answer is the id of the track.
    Publish {
        /// What it is. Each only once at a time.
        source: Source,
        /// `RtpParameters`.
        #[cfg_attr(feature = "typescript", ts(type = "unknown"))]
        rtp_parameters: Value,
        /// How large each size of a picture is that is sent at once, smallest first, in
        /// pixels on the longer side.
        #[serde(default)]
        #[cfg_attr(feature = "typescript", ts(optional = nullable))]
        sizes: Vec<u32>,
    },
    /// Stops for a while, or goes on.
    Pause {
        /// What.
        source: Source,
        /// Whether to stop.
        paused: bool,
    },
    /// Stops for good.
    Unpublish {
        /// What.
        source: Source,
    },
    /// Wants to see a track, or to see it larger or smaller.
    Watch {
        /// Which.
        track: String,
        /// How large it is drawn, in device pixels on the longer side. The server
        /// picks the smallest picture that fills it.
        size: u32,
    },
    /// The client is ready to draw a track it watches.
    Drawing {
        /// Which.
        track: String,
    },
    /// Does not want to see a track any more.
    Unwatch {
        /// Which.
        track: String,
    },
}

/// What a client is told about its media.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(
    tag = "event",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum MediaEvent {
    /// The client is in the call and can connect. Also comes when the media server
    /// had to start again: everything from before is gone then.
    Ready {
        /// `RtpCapabilities` of the server.
        #[cfg_attr(feature = "typescript", ts(type = "unknown"))]
        rtp_capabilities: Value,
        /// `TransportOptions` of the connection for what the client sends.
        #[cfg_attr(feature = "typescript", ts(type = "unknown"))]
        send: Value,
        /// The same for what it gets.
        #[cfg_attr(feature = "typescript", ts(type = "unknown"))]
        receive: Value,
        /// What others send already.
        tracks: Vec<Track>,
    },
    /// The answer to a request.
    Answer {
        /// The number the client gave it.
        id: u32,
        /// What it asked for, if anything.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "typescript", ts(optional, type = "unknown"))]
        data: Option<Value>,
        /// Why it was refused, for a log.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "typescript", ts(optional))]
        error: Option<String>,
    },
    /// Somebody sends something new.
    TrackAdded {
        /// What.
        #[serde(flatten)]
        track: Track,
    },
    /// Somebody stopped sending something.
    TrackRemoved {
        /// Which.
        track: String,
    },
    /// Something the client gets from now on: all sound, and what it watches.
    Receiving {
        /// Which track.
        track: String,
        /// The id of what the client gets, `Consumer` of mediasoup-client.
        id: String,
        /// `RtpParameters`.
        #[cfg_attr(feature = "typescript", ts(type = "unknown"))]
        rtp_parameters: Value,
    },
    /// How large others want to see something this client sends, so that it does not
    /// send what nobody looks at.
    Wanted {
        /// What.
        source: Source,
        /// Which of the sizes is the largest one somebody wants, from 0. `None` if
        /// nobody looks.
        size: Option<u8>,
    },
    /// Who watches a screen this client shares, or a camera it sends. Nobody else hears
    /// of it.
    Watched {
        /// What.
        source: Source,
        /// Everybody who does, by their id.
        by: Vec<UserId>,
    },
    /// This instance has no media server, or it does not work at the moment.
    Unavailable,
}

/// Something somebody sends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct Track {
    /// Its id.
    pub track: String,
    /// Whose it is.
    pub user_id: UserId,
    /// What it is.
    pub source: Source,
}

/// What somebody may do with media in a call. The media server holds them to it,
/// whatever their client does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Allowed {
    /// To be heard.
    pub speak: bool,
    /// To send a camera.
    pub camera: bool,
    /// To send a screen and its sound.
    pub screen: bool,
    /// To hear others.
    pub hear: bool,
}

impl Allowed {
    /// Everything.
    pub const ALL: Self = Self {
        speak: true,
        camera: true,
        screen: true,
        hear: true,
    };

    /// Whether something may be sent.
    #[must_use]
    pub const fn may_send(self, source: Source) -> bool {
        match source {
            Source::Microphone => self.speak,
            Source::Camera => self.camera,
            Source::Screen | Source::ScreenAudio => self.screen,
        }
    }
}

/// What the server tells `veyvox-media`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToMedia {
    /// Somebody joined a call.
    Enter {
        /// Their place.
        peer: Peer,
        /// The call.
        room: ConversationId,
        /// Who they are.
        user_id: UserId,
        /// What they may do.
        allowed: Allowed,
    },
    /// What somebody may do changed.
    Allow {
        /// Their place.
        peer: Peer,
        /// What they may do now.
        allowed: Allowed,
    },
    /// Somebody left.
    Leave {
        /// Their place.
        peer: Peer,
    },
    /// Somebody's client asks for something.
    Ask {
        /// Their place.
        peer: Peer,
        /// The number the client gave it.
        id: u32,
        /// What it asks for.
        request: MediaRequest,
    },
    /// Sound a bot sends.
    Sound {
        /// Its place.
        peer: Peer,
        /// An Opus packet, as base64.
        opus: String,
    },
}

impl ToMedia {
    /// Whose place it is about.
    #[must_use]
    pub const fn peer(&self) -> Peer {
        match self {
            Self::Enter { peer, .. }
            | Self::Allow { peer, .. }
            | Self::Leave { peer }
            | Self::Ask { peer, .. }
            | Self::Sound { peer, .. } => *peer,
        }
    }
}

/// How the workers of `veyvox-media` do, counted since it started.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workers {
    /// How many there should be.
    pub total: u16,
    /// How many carry calls now.
    pub available: u16,
    /// How often one was started, also those that did not get far.
    pub starts: u64,
    /// How often one that carried calls ended by itself.
    pub failures: u64,
    /// How many calls that interrupted.
    pub interrupted_calls: u64,
}

/// What `veyvox-media` tells the server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FromMedia {
    /// It runs and takes calls.
    Started,
    /// How its workers do. Comes whenever that changes.
    Workers(Workers),
    /// A call goes on that was interrupted because its worker ended.
    Recovered {
        /// How long nobody carried it.
        milliseconds: u64,
    },
    /// Something for one client.
    Tell {
        /// Whose place.
        peer: Peer,
        /// What.
        event: MediaEvent,
    },
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_request_reads_the_way_a_client_writes_it() {
        let request = serde_json::from_value(json!({
            "type": "publish", "source": "screen_audio", "rtpParameters": { "mid": "0" },
        }));

        assert_eq!(
            request.ok(),
            Some(MediaRequest::Publish {
                source: Source::ScreenAudio,
                rtp_parameters: json!({ "mid": "0" }),
                sizes: Vec::new(),
            })
        );
    }

    #[test]
    fn a_new_track_says_what_it_is_and_whose() {
        let event = MediaEvent::TrackAdded {
            track: Track {
                track: "a".to_owned(),
                user_id: UserId::new(7),
                source: Source::Camera,
            },
        };

        assert_eq!(
            serde_json::to_value(event).ok(),
            Some(
                json!({ "event": "track_added", "track": "a", "userId": "7", "source": "camera" })
            )
        );
    }

    #[test]
    fn sound_of_a_screen_needs_the_permission_for_the_screen() {
        let allowed = Allowed {
            screen: false,
            ..Allowed::ALL
        };

        assert!(!allowed.may_send(Source::ScreenAudio));
        assert!(allowed.may_send(Source::Microphone));
    }
}
