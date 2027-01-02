//! The connection for what others send.

use std::{collections::HashMap, sync::Arc};

use libwebrtc::{
    media_stream_track::MediaStreamTrack,
    peer_connection::{AnswerOptions, PeerConnection},
    session_description::{SdpType, SessionDescription},
};
use serde_json::Value;
use veyvox_call::{
    engine::LinkNews,
    negotiation::{IceParameters, Parameters, Receiving},
};
use veyvox_protocol::media::Direction;

use crate::{Audience, Remote, RtcError, links::Server, pictures::Looking, sound::Listening};

/// Something the server is about to send.
pub(crate) struct Offered {
    pub(crate) track: String,
    pub(crate) remote: Remote,
    pub(crate) id: String,
    pub(crate) parameters: Value,
}

/// Lets somebody hear or see a track. Only kept.
enum Attached {
    Sound { _listening: Listening },
    Pictures { _looking: Looking },
}

/// Something that is received.
struct Received {
    mid: String,
    remote: Remote,
    /// `None` until both ends agreed on it.
    _attached: Option<Attached>,
}

/// The connection and what is on it.
pub(crate) struct ReceiveSide {
    connection: PeerConnection,
    negotiation: Receiving,
    audience: Arc<dyn Audience>,
    server: Server,
    received: HashMap<String, Received>,
    is_connected: bool,
}

impl ReceiveSide {
    pub(crate) fn new(
        connection: PeerConnection,
        negotiation: Receiving,
        audience: Arc<dyn Audience>,
        server: Server,
    ) -> Self {
        Self {
            connection,
            negotiation,
            audience,
            server,
            received: HashMap::new(),
            is_connected: false,
        }
    }

    pub(crate) fn server(&self) -> Server {
        self.server.clone()
    }

    /// What is received, by its mid, for statistics.
    pub(crate) fn names(&self) -> HashMap<String, Remote> {
        let received = self.received.values();
        received
            .map(|received| (received.mid.clone(), received.remote))
            .collect()
    }

    /// Takes several at once and leaves others: everybody in a call comes at the same moment.
    pub(crate) async fn change(&mut self, offered: Vec<Offered>, forgotten: &[String]) {
        for track in forgotten {
            if let Some(received) = self.received.remove(track) {
                self.negotiation.close(&received.mid);
            }
        }

        let mut taken = Vec::new();
        for offered in offered {
            match self.take(&offered) {
                Ok(mid) => taken.push((offered, mid)),
                Err(error) => self.refuse(offered.track, &error),
            }
        }

        let agreed = self.agree().await;
        for (offered, mid) in taken {
            let attached = match &agreed {
                Ok(()) => self.attach(&mid, offered.remote),
                Err(error) => Err(RtcError::Sdp(error.to_string())),
            };
            match attached {
                Ok(attached) => {
                    let received = Received {
                        mid,
                        remote: offered.remote,
                        _attached: Some(attached),
                    };
                    self.received.insert(offered.track.clone(), received);
                    self.server.tell(LinkNews::Received {
                        track: offered.track,
                    });
                }
                Err(error) => {
                    self.negotiation.close(&mid);
                    self.refuse(offered.track, &error);
                }
            }
        }
    }

    fn take(&mut self, offered: &Offered) -> Result<String, RtcError> {
        let parameters: Parameters = serde_json::from_value(offered.parameters.clone())?;
        Ok(self
            .negotiation
            .add(&offered.id, offered.remote.source, &parameters)?)
    }

    fn refuse(&self, track: String, error: &RtcError) {
        self.server.tell(LinkNews::NotReceived {
            track,
            error: error.to_string(),
        });
    }

    fn attach(&self, mid: &str, remote: Remote) -> Result<Attached, RtcError> {
        let track = self
            .connection
            .transceivers()
            .into_iter()
            .find(|transceiver| transceiver.mid().as_deref() == Some(mid))
            .and_then(|transceiver| transceiver.receiver().track())
            .ok_or(RtcError::NotTaken("a track"))?;
        Ok(match track {
            MediaStreamTrack::Audio(track) => Attached::Sound {
                _listening: Listening::new(&track, self.audience.listen(remote)),
            },
            MediaStreamTrack::Video(track) => Attached::Pictures {
                _looking: Looking::new(&track, self.audience.look(remote)),
            },
        })
    }

    async fn agree(&mut self) -> Result<(), RtcError> {
        if self.negotiation.is_empty() {
            return Ok(());
        }

        let offer = SessionDescription::parse(&self.negotiation.offer(), SdpType::Offer)?;
        self.connection.set_remote_description(offer).await?;
        let answer = self
            .connection
            .create_answer(AnswerOptions::default())
            .await?
            .to_string();
        if !self.is_connected {
            self.server.connect(Direction::Receive, &answer).await?;
            self.is_connected = true;
        }
        let answer = SessionDescription::parse(&self.negotiation.fit(&answer), SdpType::Answer)?;
        self.connection.set_local_description(answer).await?;
        self.negotiation.agreed();
        Ok(())
    }

    pub(crate) async fn restart(&mut self, ice: IceParameters) -> Result<(), RtcError> {
        self.negotiation.set_ice(ice);
        if self.is_connected {
            self.agree().await
        } else {
            Ok(())
        }
    }
}
