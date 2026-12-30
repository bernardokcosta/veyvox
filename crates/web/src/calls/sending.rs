//! The connection for what this client sends.

use std::{collections::HashMap, rc::Rc};

use serde_json::{Value, json};
use veyvox_call::{
    engine::{Keep, Layer, LinkNews, Outgoing},
    negotiation::{self, IceParameters, NegotiationError, Sending, form_name, layered_mode},
};
use veyvox_protocol::media::{Direction, MediaRequest, Source};
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{
    MediaStream, RtcOfferOptions, RtcPeerConnection, RtcRtpSender, RtcRtpTransceiver,
    RtcRtpTransceiverDirection, RtcRtpTransceiverInit, RtcSdpType,
    js_sys::{Array, Reflect},
};

use super::{
    capture::Feeds,
    links::{RtcError, Server, description, object, text_of},
};
use crate::browser::done;

/// Something that is sent.
struct Sent {
    mid: String,
    transceiver: RtcRtpTransceiver,
}

/// The connection and what is on it.
pub(super) struct SendSide {
    connection: RtcPeerConnection,
    negotiation: Sending,
    feeds: Rc<Feeds>,
    server: Server,
    sent: HashMap<Source, Sent>,
    is_connected: bool,
}

impl SendSide {
    pub(super) fn new(
        connection: RtcPeerConnection,
        negotiation: Sending,
        feeds: Rc<Feeds>,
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

    pub(super) fn server(&self) -> Server {
        self.server.clone()
    }

    /// What is sent, by its mid, for statistics.
    pub(super) fn names(&self) -> HashMap<String, Source> {
        let sent = self.sent.iter();
        sent.map(|(source, sent)| (sent.mid.clone(), *source))
            .collect()
    }

    pub(super) async fn send(&mut self, source: Source, turn: u32, outgoing: &Outgoing) {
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
        let track = self
            .feeds
            .track(source)
            .ok_or(RtcError::NotTaken("what is not captured"))?;
        let wish = RtcRtpTransceiverInit::new();
        wish.set_direction(RtcRtpTransceiverDirection::Sendonly);
        // Somebody else can play it together with what else is in it.
        wish.set_streams(&Array::of1(&MediaStream::new()?.into()));
        wish.set_send_encodings(&object(&encodings(source, outgoing)));
        // It throws what is not in the declaration, for encodings a browser does not know.
        let add = Reflect::get(&self.connection, &"addTransceiver".into())?;
        let add: web_sys::js_sys::Function = add.dyn_into()?;
        let transceiver: RtcRtpTransceiver =
            add.call2(&self.connection, &track, &wish)?.dyn_into()?;

        let parameters = match self.negotiate(&transceiver, outgoing).await {
            Ok(parameters) => parameters,
            Err(error) => {
                self.give_up(&transceiver).await;
                return Err(error);
            }
        };
        let mid = parameters.mid.clone().unwrap_or_default();
        self.sent.insert(source, Sent { mid, transceiver });
        self.keep(source, outgoing.keep).await;
        // Another device may have been chosen meanwhile.
        self.follow(source).await;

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
        transceiver: &RtcRtpTransceiver,
        outgoing: &Outgoing,
    ) -> Result<negotiation::Parameters, RtcError> {
        let offer = done(self.connection.create_offer()).await?;
        let text = text_of(&offer)?;
        self.connect(&text).await?;
        self.describe_here(&text).await?;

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

    async fn describe_here(&self, offer: &str) -> Result<(), JsValue> {
        let offer = description(RtcSdpType::Offer, offer);
        done(self.connection.set_local_description(&offer))
            .await
            .map(|_| ())
    }

    async fn answer(&mut self) -> Result<(), RtcError> {
        let answer = description(RtcSdpType::Answer, &self.negotiation.answer());
        done(self.connection.set_remote_description(&answer)).await?;
        Ok(())
    }

    async fn agree(&mut self, wish: &RtcOfferOptions) -> Result<(), RtcError> {
        let offer = done(self.connection.create_offer_with_rtc_offer_options(wish)).await?;
        self.describe_here(&text_of(&offer)?).await?;
        self.answer().await
    }

    /// Takes back an offer nobody answered, so that the next one works.
    async fn give_up(&self, transceiver: &RtcRtpTransceiver) {
        let nothing = description(RtcSdpType::Rollback, "");
        let undone = done(self.connection.set_local_description(&nothing)).await;
        tracing::debug!(is_undone = undone.is_ok(), "an offer came to nothing");
        transceiver.stop();
    }

    pub(super) async fn stop(&mut self, source: Source) {
        let Some(Sent { mid, transceiver }) = self.sent.remove(&source) else {
            return;
        };

        let sender = transceiver.sender();
        log(done(sender.replace_track(None)).await);
        self.connection.remove_track(&sender);
        if self.negotiation.close(&mid) {
            transceiver.stop();
        }
        if let Err(error) = self.agree(&RtcOfferOptions::new()).await {
            tracing::warn!(?source, %error, "cannot end something that was sent");
        }
    }

    /// Goes on with what is captured now, without anybody noticing.
    pub(super) async fn follow(&self, source: Source) {
        let (Some(sent), Some(track)) = (self.sent.get(&source), self.feeds.track(source)) else {
            return;
        };
        let sender = sent.transceiver.sender();
        if sender
            .track()
            .is_none_or(|before| before.id() != track.id())
        {
            log(done(sender.replace_track(Some(&track))).await);
        }
    }

    pub(super) async fn tune(
        &self,
        source: Source,
        layers: &[Layer],
        largest: Option<u8>,
        keep: Keep,
    ) {
        let Some(sent) = self.sent.get(&source) else {
            return;
        };
        let sender = sent.transceiver.sender();
        let parameters: JsValue = sender.get_parameters().into();
        for (index, (encoding, layer)) in forms(&parameters).zip(layers).enumerate() {
            let is_active = largest.is_some_and(|largest| index <= usize::from(largest));
            set(&encoding, "active", &is_active.into());
            set(&encoding, "maxBitrate", &layer.max_bitrate.into());
            if let Some(rate) = layer.max_framerate {
                set(&encoding, "maxFramerate", &rate.into());
            }
            if !source.is_audio() {
                set(
                    &encoding,
                    "scaleResolutionDownBy",
                    &layer.scale_down_by.into(),
                );
            }
        }
        if !source.is_audio() {
            set(
                &parameters,
                "degradationPreference",
                &preference(keep).into(),
            );
        }
        apply(&sender, &parameters).await;
    }

    async fn keep(&self, source: Source, keep: Keep) {
        if let Some(sent) = self.sent.get(&source).filter(|_| !source.is_audio()) {
            let sender = sent.transceiver.sender();
            let parameters: JsValue = sender.get_parameters().into();
            set(
                &parameters,
                "degradationPreference",
                &preference(keep).into(),
            );
            apply(&sender, &parameters).await;
        }
    }

    pub(super) async fn restart(&mut self, ice: IceParameters) -> Result<(), RtcError> {
        self.negotiation.set_ice(ice);
        if !self.is_connected {
            return Ok(());
        }
        let wish = RtcOfferOptions::new();
        wish.set_ice_restart(true);
        self.agree(&wish).await
    }
}

/// Every size something is encoded in.
fn forms(parameters: &JsValue) -> impl Iterator<Item = JsValue> {
    let forms = Reflect::get(parameters, &"encodings".into()).unwrap_or_default();
    Array::from(&forms).into_iter()
}

fn set(object: &JsValue, name: &str, value: &JsValue) {
    let _ = Reflect::set(object, &name.into(), value);
}

async fn apply(sender: &RtcRtpSender, parameters: &JsValue) {
    let applied = sender.set_parameters_with_parameters(parameters.unchecked_ref());
    // It goes on as it was, which is no reason to end it.
    log(done(applied).await);
}

fn encodings(source: Source, outgoing: &Outgoing) -> Value {
    let layers = &outgoing.layers;
    let has_forms = layers.len() > 1;
    let mode = layered_mode(outgoing.codec).filter(|_| has_forms);
    // Speech goes before everything else when there is not room for all of it.
    let priority = match source {
        Source::Microphone => "high",
        _ => "low",
    };
    let encoding = |(index, layer): (usize, &Layer)| {
        let mut encoding = json!({
            "maxBitrate": layer.max_bitrate,
            "priority": priority,
            "networkPriority": priority,
        });
        if let Some(rate) = layer.max_framerate {
            encoding["maxFramerate"] = rate.into();
        }
        if has_forms {
            encoding["rid"] = form_name(index).into();
        }
        if !source.is_audio() {
            encoding["scaleResolutionDownBy"] = layer.scale_down_by.into();
        }
        if let Some(mode) = mode {
            encoding["scalabilityMode"] = mode.into();
        }
        encoding
    };
    layers.iter().enumerate().map(encoding).collect()
}

const fn preference(keep: Keep) -> &'static str {
    match keep {
        Keep::Balanced => "balanced",
        Keep::Size => "maintain-resolution",
        Keep::Rate => "maintain-framerate",
    }
}

fn log(done: Result<JsValue, JsValue>) {
    if let Err(error) = done {
        tracing::warn!(?error, "WebRTC did not do what it should");
    }
}
