//! The connection for what others send.

use std::{collections::HashMap, rc::Rc};

use serde_json::Value;
use veyvox_call::{
    engine::{LinkNews, View},
    negotiation::{IceParameters, Parameters, Receiving},
};
use veyvox_protocol::media::Direction;
use wasm_bindgen::JsCast as _;
use web_sys::{MediaStreamTrack, RtcPeerConnection, RtcRtpTransceiver, RtcSdpType};

use super::{
    gallery::Gallery,
    links::{RtcError, Server, description, text_of},
    sound::Sound,
};
use crate::{browser::done, stats::Remote};

/// Something the server is about to send.
pub(super) struct Offered {
    pub(super) track: String,
    pub(super) remote: Remote,
    pub(super) id: String,
    pub(super) parameters: Value,
}

/// Something that is received. It is heard or seen until this is dropped.
struct Received {
    mid: String,
    remote: Remote,
    /// The name of the track in the browser.
    id: String,
    sound: Rc<Sound>,
    gallery: Rc<Gallery>,
}

impl Received {
    fn view(&self) -> View {
        View {
            user_id: Some(self.remote.user_id),
            source: self.remote.source,
        }
    }
}

impl Drop for Received {
    fn drop(&mut self) {
        if self.remote.source.is_audio() {
            self.sound.stop_hearing(&self.id);
        } else {
            self.gallery.take_down(self.view(), &self.id);
        }
    }
}

/// The connection and what is on it.
pub(super) struct ReceiveSide {
    connection: RtcPeerConnection,
    negotiation: Receiving,
    sound: Rc<Sound>,
    gallery: Rc<Gallery>,
    server: Server,
    received: HashMap<String, Received>,
    is_connected: bool,
}

impl ReceiveSide {
    pub(super) fn new(
        connection: RtcPeerConnection,
        negotiation: Receiving,
        sound: Rc<Sound>,
        gallery: Rc<Gallery>,
        server: Server,
    ) -> Self {
        Self {
            connection,
            negotiation,
            sound,
            gallery,
            server,
            received: HashMap::new(),
            is_connected: false,
        }
    }

    pub(super) fn server(&self) -> Server {
        self.server.clone()
    }

    /// What is received, by its mid, for statistics.
    pub(super) fn names(&self) -> HashMap<String, Remote> {
        let received = self.received.values();
        received
            .map(|received| (received.mid.clone(), received.remote))
            .collect()
    }

    /// Takes several at once and leaves others: everybody in a call comes at the same moment.
    pub(super) async fn change(&mut self, offered: Vec<Offered>, forgotten: &[String]) {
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
                Err(error) => Err(RtcError::Refused(error.to_string())),
            };
            match attached {
                Ok(received) => {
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

    fn attach(&self, mid: &str, remote: Remote) -> Result<Received, RtcError> {
        let track: MediaStreamTrack = self
            .connection
            .get_transceivers()
            .iter()
            .filter_map(|it| it.dyn_into::<RtcRtpTransceiver>().ok())
            .find(|transceiver| transceiver.mid().as_deref() == Some(mid))
            .map(|transceiver| transceiver.receiver().track())
            .ok_or(RtcError::NotTaken("a track"))?;
        let received = Received {
            mid: mid.to_owned(),
            remote,
            id: track.id(),
            sound: Rc::clone(&self.sound),
            gallery: Rc::clone(&self.gallery),
        };
        if remote.source.is_audio() {
            self.sound.hear(remote, &track)?;
        } else {
            self.gallery.put_up(received.view(), &track, None)?;
        }
        Ok(received)
    }

    async fn agree(&mut self) -> Result<(), RtcError> {
        if self.negotiation.is_empty() {
            return Ok(());
        }

        let offer = description(RtcSdpType::Offer, &self.negotiation.offer());
        done(self.connection.set_remote_description(&offer)).await?;
        let answer = text_of(&done(self.connection.create_answer()).await?)?;
        if !self.is_connected {
            self.server.connect(Direction::Receive, &answer).await?;
            self.is_connected = true;
        }
        let answer = description(RtcSdpType::Answer, &self.negotiation.fit(&answer));
        done(self.connection.set_local_description(&answer)).await?;
        self.negotiation.agreed();
        Ok(())
    }

    pub(super) async fn restart(&mut self, ice: IceParameters) -> Result<(), RtcError> {
        self.negotiation.set_ice(ice);
        if self.is_connected {
            self.agree().await
        } else {
            Ok(())
        }
    }
}
