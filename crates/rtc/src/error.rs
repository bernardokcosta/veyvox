//! What can go wrong with a connection.

use veyvox_call::negotiation::NegotiationError;

/// Why a connection does not do what it should. For logs: people hear what the rules of a
/// call make of it.
#[derive(Debug, thiserror::Error)]
pub enum RtcError {
    /// WebRTC says no.
    #[error("WebRTC: {}", .0.message)]
    Refused(libwebrtc::RtcError),
    /// WebRTC cannot read what it should answer.
    #[error("an SDP cannot be read: {0}")]
    Sdp(String),
    /// Both ends have nothing in common.
    #[error(transparent)]
    Negotiation(#[from] NegotiationError),
    /// The server did not say what it was asked for.
    #[error("the server did not take {0}")]
    NotTaken(&'static str),
    /// The rules of the call sent something else than they should.
    #[error("not readable: {0}")]
    Unreadable(#[from] serde_json::Error),
}

impl From<libwebrtc::RtcError> for RtcError {
    fn from(error: libwebrtc::RtcError) -> Self {
        Self::Refused(error)
    }
}

impl From<libwebrtc::session_description::SdpParseError> for RtcError {
    fn from(error: libwebrtc::session_description::SdpParseError) -> Self {
        Self::Sdp(format!("{}: {}", error.description, error.line))
    }
}
