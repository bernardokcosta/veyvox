//! The connection for what this client sends.

use std::collections::HashMap;

use libwebrtc::{
    media_stream_track::MediaStreamTrack,
    peer_connection::{OfferOptions, PeerConnection},
    rtp_parameters::{DegradationPreference, Priority, RtpEncodingParameters},
    rtp_transceiver::{RtpTransceiver, RtpTransceiverDirection, RtpTransceiverInit},
    session_description::{SdpType, SessionDescription},
};
use veyvox_call::{
    engine::{Keep, Layer, LinkNews, Outgoing},
    negotiation::{self, IceParameters, NegotiationError, Sending, form_name, layered_mode},
};
use veyvox_protocol::media::{Direction, MediaRequest, Source};

use crate::{Feeds, RtcError, links::Server};

/// What somebody else can play together.
const STREAM: &str = "veyvox";

impl Feeds {
    fn track(&self, source: Source) -> MediaStreamTrack {
        match source {
            Source::Microphone => self.microphone.track(),
            Source::ScreenAudio => self.screen_sound.track(),
            Source::Camera => self.camera.track(),
            Source::Screen => self.screen.track(),
        }
    }
}

/// Something that is sent.
struct Sent {
    mid: String,
    transceiver: RtpTransceiver,
}

/// The connection and what is on it.
pub(crate) struct SendSide {
    connection: PeerConnection,
    negotiation: Sending,
    feeds: Feeds,
    server: Server,
    sent: HashMap<Source, Sent>,
    is_connected: bool,
}

impl SendSide {
    pub(crate) fn new(
        connection: PeerConnection,
        negotiation: Sending,
        feeds: Feeds,
        server: Server,
    ) -> Self {
        Self {
            connection,
            negotiation,
            feeds,
            server,
            sent: HashMap::new(),
            is_connected: false,
        }
    }

    pub(crate) fn server(&self) -> Server {
        self.server.clone()
    }

    /// What is sent, by its mid, for statistics.
    pub(crate) fn names(&self) -> HashMap<String, Source> {
        let sent = self.sent.iter();
        sent.map(|(source, sent)| (sent.mid.clone(), *source))
            .collect()
    }

    pub(crate) async fn send(&mut self, source: Source, turn: u32, outgoing: &Outgoing) {
        self.stop(source).await;

        let news = match self.publish(source, outgoing).await {
            Ok(()) => LinkNews::Sent { source, turn },
            Err(error) => {
                self.stop(source).await;
                LinkNews::NotSent {
                    source,
                    turn,
                    error: error.to_string(),
                }
            }
        };
        self.server.tell(news);
    }

    async fn publish(&mut self, source: Source, outgoing: &Outgoing) -> Result<(), RtcError> {
        let init = RtpTransceiverInit {
            direction: RtpTransceiverDirection::SendOnly,
            stream_ids: vec![STREAM.to_owned()],
            send_encodings: encodings(source, outgoing),
        };
        let transceiver = self
            .connection
            .add_transceiver(self.feeds.track(source), init)?;

        let parameters = match self.negotiate(&transceiver, outgoing).await {
            Ok(parameters) => parameters,
            Err(error) => {
                self.give_up(&transceiver).await;
                return Err(error);
            }
        };
        let mid = parameters.mid.clone().unwrap_or_default();
        self.sent.insert(source, Sent { mid, transceiver });
        self.keep(source, outgoing.keep);

        let request = MediaRequest::Publish {
            source,
            rtp_parameters: serde_json::to_value(&parameters)?,
            sizes: outgoing.sizes.clone(),
        };
        self.server
            .ask(request)
            .await
            .map(|_| ())
            .ok_or(RtcError::NotTaken("something new"))
    }

    /// Lets both ends agree on a new track. Until the end nothing of it is certain.
    async fn negotiate(
        &mut self,
        transceiver: &RtpTransceiver,
        outgoing: &Outgoing,
    ) -> Result<negotiation::Parameters, RtcError> {
        let offer = self
            .connection
            .create_offer(OfferOptions::default())
            .await?;
        let text = offer.to_string();
        self.connect(&text).await?;
        self.connection.set_local_description(offer).await?;

        let mid = transceiver
            .mid()
            .ok_or(NegotiationError::Unreadable("mid"))?;
        let parameters = self.negotiation.add(&text, &mid, outgoing)?;
        let answered = self.answer().await;
        if answered.is_err() {
            self.negotiation.close(&mid);
        }
        answered.map(|()| parameters)
    }

    /// Tells the server the certificate of this end, once.
    async fn connect(&mut self, offer: &str) -> Result<(), RtcError> {
        if self.is_connected {
            return Ok(());
        }
        self.server.connect(Direction::Send, offer).await?;
        self.is_connected = true;
        Ok(())
    }

    async fn answer(&mut self) -> Result<(), RtcError> {
        let answer = SessionDescription::parse(&self.negotiation.answer(), SdpType::Answer)?;
        Ok(self.connection.set_remote_description(answer).await?)
    }

    async fn agree(&mut self, options: OfferOptions) -> Result<(), RtcError> {
        let offer = self.connection.create_offer(options).await?;
        self.connection.set_local_description(offer).await?;
        self.answer().await
    }

    /// Takes back an offer nobody answered, so that the next one works.
    async fn give_up(&self, transceiver: &RtpTransceiver) {
        if let Ok(nothing) = SessionDescription::parse("", SdpType::Rollback) {
            let undone = self.connection.set_local_description(nothing).await;
            tracing::debug!(is_undone = undone.is_ok(), "an offer came to nothing");
        }
        log(transceiver.stop());
    }

    pub(crate) async fn stop(&mut self, source: Source) {
        let Some(Sent { mid, transceiver }) = self.sent.remove(&source) else {
            return;
        };

        log(transceiver.sender().set_track(None));
        log(self.connection.remove_track(transceiver.sender()));
        if self.negotiation.close(&mid) {
            log(transceiver.stop());
        }
        if let Err(error) = self.agree(OfferOptions::default()).await {
            tracing::warn!(?source, %error, "cannot end something that was sent");
        }
    }

    pub(crate) fn tune(&self, source: Source, layers: &[Layer], largest: Option<u8>, keep: Keep) {
        let Some(sent) = self.sent.get(&source) else {
            return;
        };

        let sender = sent.transceiver.sender();
        let mut parameters = sender.parameters();
        for (index, (encoding, layer)) in parameters.encodings.iter_mut().zip(layers).enumerate() {
            encoding.active = largest.is_some_and(|largest| index <= usize::from(largest));
            encoding.max_bitrate = Some(u64::from(layer.max_bitrate));
            encoding.max_framerate = layer.max_framerate.map(f64::from);
            if !source.is_audio() {
                encoding.scale_resolution_down_by = Some(layer.scale_down_by);
            }
        }
        if !source.is_audio() {
            parameters.set_degradation_preference(preference(keep));
        }
        log(sender.set_parameters(parameters));
    }

    fn keep(&self, source: Source, keep: Keep) {
        if let Some(sent) = self.sent.get(&source).filter(|_| !source.is_audio()) {
            let sender = sent.transceiver.sender();
            let mut parameters = sender.parameters();
            parameters.set_degradation_preference(preference(keep));
            log(sender.set_parameters(parameters));
        }
    }

    pub(crate) async fn restart(&mut self, ice: IceParameters) -> Result<(), RtcError> {
        self.negotiation.set_ice(ice);
        if !self.is_connected {
            return Ok(());
        }
        let options = OfferOptions {
            ice_restart: true,
            ..OfferOptions::default()
        };
        self.agree(options).await
    }
}

fn encodings(source: Source, outgoing: &Outgoing) -> Vec<RtpEncodingParameters> {
    let layers = &outgoing.layers;
    let has_forms = layers.len() > 1;
    let mode = layered_mode(outgoing.codec).filter(|_| has_forms);
    let encoding = |(index, layer): (usize, &Layer)| RtpEncodingParameters {
        max_bitrate: Some(u64::from(layer.max_bitrate)),
        max_framerate: layer.max_framerate.map(f64::from),
        // Speech goes before everything else when there is not room for all of it.
        priority: match source {
            Source::Microphone => Priority::High,
            _ => Priority::Low,
        },
        rid: if has_forms {
            form_name(index)
        } else {
            String::new()
        },
        scale_resolution_down_by: (!source.is_audio()).then_some(layer.scale_down_by),
        scalability_mode: mode.map(str::to_owned),
        ..RtpEncodingParameters::default()
    };
    layers.iter().enumerate().map(encoding).collect()
}

const fn preference(keep: Keep) -> DegradationPreference {
    match keep {
        Keep::Balanced => DegradationPreference::Balanced,
        Keep::Size => DegradationPreference::MaintainResolution,
        Keep::Rate => DegradationPreference::MaintainFramerate,
    }
}

fn log(done: Result<(), libwebrtc::RtcError>) {
    if let Err(error) = done {
        tracing::warn!(error = error.message, "WebRTC did not do what it should");
    }
}
