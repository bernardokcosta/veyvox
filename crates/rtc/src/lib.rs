//! The connections of a call, on the WebRTC of Chromium.
//!
//! This is the only place that knows libwebrtc, and with it the `FFmpeg` that is a part of it,
//! which reads [films](FilmFile) where the system does not. It carries out what
//! [`veyvox_call::engine::LinkOrder`] says, takes sound and pictures from [`Feeds`], and
//! hands what others send to an [`Audience`]. What it does not do: open devices, draw, or
//! decide anything.

mod codecs;
mod encoder;
mod error;
#[cfg(not(target_os = "android"))]
mod film;
mod links;
mod pictures;
mod processing;
mod receiving;
mod sending;
mod sound;
mod stats;

use std::sync::Arc;

pub use encoder::Builtin;
pub use error::RtcError;
#[cfg(not(target_os = "android"))]
pub use film::FilmFile;
use libwebrtc::{
    MediaType,
    peer_connection::{OfferOptions, PeerConnection},
    peer_connection_factory::{PeerConnectionFactory, RtcConfiguration},
    rtp_transceiver::{RtpTransceiverDirection, RtpTransceiverInit},
};
pub use links::{Links, Teller};
pub use pictures::{Hint, PictureFeed, PictureSink};
pub use processing::{Processing, ProcessingSetup};
pub use sound::{CHANNELS_HEARD, FRAME, RATE, SoundFeed, SoundSink, pull};
use tokio::sync::OnceCell;
use veyvox_call::negotiation::Abilities;
use veyvox_domain::ids::UserId;
use veyvox_protocol::media::Source;
use veyvox_video::Codecs;
#[cfg(target_os = "android")]
pub use veyvox_video::FilmFile;

/// Everything this client can send.
#[derive(Clone)]
#[expect(missing_docs, reason = "the names of the sources")]
pub struct Feeds {
    pub microphone: SoundFeed,
    pub screen_sound: SoundFeed,
    pub camera: PictureFeed,
    pub screen: PictureFeed,
}

/// Something that somebody else sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Remote {
    /// Whose it is.
    pub user_id: UserId,
    /// What it is.
    pub source: Source,
}

/// Who hears and sees what others send. A sink is dropped when nothing more comes.
pub trait Audience: Send + Sync {
    /// Somebody can be heard from now on.
    fn listen(&self, remote: Remote) -> Arc<dyn SoundSink>;
    /// Somebody can be seen from now on.
    fn look(&self, remote: Remote) -> Arc<dyn PictureSink>;
}

/// WebRTC with its threads. There is one in a program.
#[derive(Clone)]
pub struct Rtc {
    factory: PeerConnectionFactory,
    own: Arc<OnceCell<Abilities>>,
}

impl Rtc {
    /// Starts it, with the codecs of this computer. The first call decides which.
    #[must_use]
    pub fn new(codecs: Arc<dyn Codecs>) -> Self {
        if !codecs::install(codecs) {
            tracing::warn!("WebRTC has its codecs already");
        }
        // Speakers have a clock of their own, and ask when they need something.
        sound::take_over_playout();

        Self {
            factory: PeerConnectionFactory::default(),
            own: Arc::default(),
        }
    }

    /// Makes what a call can send. Has to be called where tokio runs.
    #[must_use]
    pub fn feeds(&self) -> Feeds {
        Feeds {
            microphone: SoundFeed::new(&self.factory, "microphone", 1),
            screen_sound: SoundFeed::new(&self.factory, "screen-sound", 2),
            camera: PictureFeed::new(&self.factory, "camera", false),
            screen: PictureFeed::new(&self.factory, "screen", true),
        }
    }

    fn connect(&self) -> Result<PeerConnection, RtcError> {
        Ok(self
            .factory
            .create_peer_connection(RtcConfiguration::default())?)
    }

    /// What this computer can play and send.
    async fn abilities(&self) -> Result<&Abilities, RtcError> {
        self.own
            .get_or_try_init(async || {
                let connection = self.connect()?;
                for (kind, direction) in [
                    (MediaType::Audio, RtpTransceiverDirection::RecvOnly),
                    (MediaType::Video, RtpTransceiverDirection::RecvOnly),
                    (MediaType::Video, RtpTransceiverDirection::SendOnly),
                ] {
                    let init = RtpTransceiverInit {
                        direction,
                        stream_ids: Vec::new(),
                        send_encodings: Vec::new(),
                    };
                    connection.add_transceiver_for_media(kind, init)?;
                }
                let offer = connection.create_offer(OfferOptions::default()).await;
                connection.close();
                Ok(Abilities::of(&offer?.to_string()))
            })
            .await
    }
}
