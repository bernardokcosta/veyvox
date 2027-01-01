//! One call: who sends what, and who gets it.
//!
//! Everything about a call happens in one task, one thing after another, so nothing
//! here has to think about two people doing something at the same time. The packets
//! themselves never come here; mediasoup carries them on a thread of its own.

use std::{
    collections::HashMap,
    fmt::Display,
    num::{NonZeroU8, NonZeroU32},
};

use base64::{Engine as _, prelude::BASE64_STANDARD};
use mediasoup::prelude::*;
use serde_json::{Value, json};
use tokio::{
    sync::mpsc,
    time::{Instant, MissedTickBehavior, interval, sleep_until},
};
use veyvox_domain::ids::UserId;
use veyvox_protocol::media::{
    Allowed, Direction, FromMedia, MediaEvent, MediaRequest, Peer, Source, ToMedia, Track,
};

use self::steady::{CHECK_EVERY, Look, Steady};
use crate::{addresses::Addresses, codecs::OPUS_PAYLOAD_TYPE, sound::Playback};

mod steady;

/// What a connection is taken to carry before it was measured, in bits a second.
/// Enough for a small picture at once, without flooding a weak one.
const FIRST_BITRATE: u32 = 1_000_000;
/// What a connection is taken to carry at least, in bits a second: a voice and the
/// smallest picture. Below that every picture would stop, and the estimate can be wrong.
/// On a computer whose clock is 9 % slow, which virtual machines do have, it fell until
/// nothing was left; with this the picture stays, small. On a network of 350 kbit/s it
/// changed nothing.
const LOWEST_BITRATE: u32 = 400_000;
/// Everybody who starts to watch needs a whole picture, which is large. Those who come
/// within this many milliseconds share one.
const KEY_FRAME_DELAY: u32 = 500;
/// How much more of a scarce connection a shared screen gets than a camera.
const SCREEN_PRIORITY: u8 = 3;
const CAMERA_PRIORITY: u8 = 1;
/// The number of the stream of a bot, the only one of its connection.
const BOT_STREAM: u32 = 1;

/// Why a client did not get what it asked for. For its log, not for people.
type Refusal = String;
type Answer = Result<Option<Value>, Refusal>;

pub struct Call {
    router: Router,
    server: WebRtcServer,
    addresses: Addresses,
    events: mpsc::Sender<FromMedia>,
    places: HashMap<Peer, Place>,
}

/// Somebody in the call.
struct Place {
    user_id: UserId,
    allowed: Allowed,
    send: WebRtcTransport,
    receive: WebRtcTransport,
    /// What their client can play, once it said so.
    plays: Option<RtpCapabilities>,
    sending: HashMap<Source, Sending>,
    getting: HashMap<String, Getting>,
    steady: Steady,
    bot: Option<BotSound>,
}

struct Sending {
    producer: Producer,
    /// How large each picture is that is sent at once, smallest first.
    sizes: Vec<u32>,
    /// Whether the client itself stopped for a while.
    is_paused: bool,
    /// The largest size somebody wants, as the client was told.
    wanted: Option<u8>,
    /// Who watches, as the client was told.
    watchers: Vec<UserId>,
}

struct Getting {
    consumer: Consumer,
    source: Source,
    /// Which of the sizes they want.
    size: u8,
}

impl Getting {
    /// Says which size they may get at most: of a screen only the smallest while their
    /// connection is too narrow for more.
    async fn prefer(&self, is_small: bool) -> Result<(), Refusal> {
        let size = size_now(self.source, self.size, is_small);
        let preferred = self.consumer.set_preferred_layers(layers(size));
        preferred.await.map_err(text)
    }
}

/// Which of the sizes somebody may get at most, who wants `size`.
fn size_now(source: Source, size: u8, is_small: bool) -> u8 {
    if is_small && source == Source::Screen {
        0
    } else {
        size
    }
}

struct BotSound {
    producer: DirectProducer,
    playback: Playback,
    // Its end is the end of the producer.
    _transport: DirectTransport,
}

impl Call {
    pub fn new(
        router: Router,
        server: WebRtcServer,
        addresses: Addresses,
        events: mpsc::Sender<FromMedia>,
    ) -> Self {
        Self {
            router,
            server,
            addresses,
            events,
            places: HashMap::new(),
        }
    }

    /// Does what it is told until nobody can tell it anything any more.
    pub async fn run(mut self, mut orders: mpsc::Receiver<ToMedia>) {
        let mut check = interval(CHECK_EVERY);
        check.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            let sound_at = self
                .places
                .values()
                .filter_map(|place| place.bot.as_ref()?.playback.next_at())
                .min();
            tokio::select! {
                order = orders.recv() => match order {
                    Some(order) => self.obey(order).await,
                    None => return,
                },
                () = sleep_until(sound_at.unwrap_or_else(Instant::now)), if sound_at.is_some() => {
                    self.play_sound();
                }
                _ = check.tick() => {
                    for place in self.places.values_mut() {
                        log(place.keep_steady().await);
                    }
                }
            }
        }
    }

    async fn obey(&mut self, order: ToMedia) {
        match order {
            ToMedia::Enter {
                peer,
                user_id,
                allowed,
                ..
            } => self.enter(peer, user_id, allowed).await,
            ToMedia::Allow { peer, allowed } => self.allow(peer, allowed).await,
            ToMedia::Leave { peer } => self.leave(peer).await,
            ToMedia::Ask { peer, id, request } => {
                let (data, error) = match self.answer(peer, request).await {
                    Ok(data) => (data, None),
                    Err(refusal) => {
                        tracing::info!(peer, %refusal, "a client did not get what it asked for");
                        (None, Some(refusal))
                    }
                };
                self.tell(peer, MediaEvent::Answer { id, data, error })
                    .await;
            }
            ToMedia::Sound { peer, opus } => {
                if let Err(refusal) = self.hear_bot(peer, &opus).await {
                    tracing::info!(peer, %refusal, "the sound of a bot is not played");
                }
            }
        }
    }

    async fn tell(&self, peer: Peer, event: MediaEvent) {
        // Without the server there is nobody to tell, and this program ends anyway.
        drop(self.events.send(FromMedia::Tell { peer, event }).await);
    }

    async fn enter(&mut self, peer: Peer, user_id: UserId, allowed: Allowed) {
        let place = async {
            Ok::<_, Refusal>(Place {
                user_id,
                allowed,
                send: self.open_transport().await?,
                receive: self.open_transport().await?,
                plays: None,
                sending: HashMap::new(),
                getting: HashMap::new(),
                steady: Steady::default(),
                bot: None,
            })
        };
        let place = match place.await {
            Ok(place) => place,
            Err(refusal) => {
                tracing::error!(%refusal, "somebody cannot enter a call");
                return self.tell(peer, MediaEvent::Unavailable).await;
            }
        };

        let addresses = self.addresses.get().await;
        let ready = MediaEvent::Ready {
            rtp_capabilities: json!(self.router.rtp_capabilities()),
            send: describe(&place.send, &addresses),
            receive: describe(&place.receive, &addresses),
            tracks: self.tracks(),
        };
        self.places.insert(peer, place);
        self.tell(peer, ready).await;
    }

    async fn open_transport(&self) -> Result<WebRtcTransport, Refusal> {
        let mut options = WebRtcTransportOptions::new_with_server(self.server.id());
        options.prefer_udp = true;
        options.initial_available_outgoing_bitrate = Some(FIRST_BITRATE.into());
        options.min_outgoing_bitrate = Some(LOWEST_BITRATE.into());
        self.router
            .create_webrtc_transport(options)
            .await
            .map_err(text)
    }

    fn tracks(&self) -> Vec<Track> {
        self.places
            .values()
            .flat_map(|place| {
                place.sending.iter().map(|(source, sending)| Track {
                    track: sending.producer.id().to_string(),
                    user_id: place.user_id,
                    source: *source,
                })
            })
            .collect()
    }

    async fn leave(&mut self, peer: Peer) {
        let Some(place) = self.places.remove(&peer) else {
            return;
        };
        for sending in place.sending.values() {
            self.forget_track(&sending.producer.id().to_string()).await;
        }
        for track in place.getting.keys() {
            self.update_wanted(track).await;
        }
    }

    /// Changes what somebody may do. A microphone only falls silent, because it may
    /// speak again; a picture ends.
    async fn allow(&mut self, peer: Peer, allowed: Allowed) {
        let Some(place) = self.places.get_mut(&peer) else {
            return;
        };
        let before = std::mem::replace(&mut place.allowed, allowed);

        if before.hear != allowed.hear {
            for getting in place
                .getting
                .values()
                .filter(|getting| getting.source.is_audio())
            {
                log(set_paused_for(&getting.consumer, !allowed.hear).await);
            }
        }
        if let Some(sending) = place.sending.get(&Source::Microphone) {
            log(set_paused(&sending.producer, sending.is_paused || !allowed.speak).await);
        }

        let forbidden: Vec<_> = place
            .sending
            .keys()
            .copied()
            .filter(|source| *source != Source::Microphone && !allowed.may_send(*source))
            .collect();
        for source in forbidden {
            self.stop_sending(peer, source).await;
        }
    }

    async fn answer(&mut self, peer: Peer, request: MediaRequest) -> Answer {
        // Whoever connects says first what they play. Anything before that was asked of
        // the worker the call was with, and would break the new connections.
        let is_listening = matches!(request, MediaRequest::Listen { .. });
        if !is_listening && self.place(peer)?.plays.is_none() {
            return Err("it did not say what it plays".to_owned());
        }

        match request {
            MediaRequest::Listen { rtp_capabilities } => {
                let plays = serde_json::from_value(rtp_capabilities).map_err(text)?;
                let place = self.place(peer)?;
                place.plays = Some(plays);
                // What was asked of an earlier worker can come first, and the client was not
                // ready for what it got then.
                place
                    .getting
                    .retain(|_, getting| getting.source != Source::Microphone);

                let microphones: Vec<_> = self
                    .tracks_of_others(peer)
                    .filter(|(source, _)| *source == Source::Microphone)
                    .map(|(_, track)| track)
                    .collect();
                for track in microphones {
                    self.send_to(peer, &track, 0).await?;
                }
                Ok(None)
            }
            MediaRequest::Connect {
                direction,
                dtls_parameters,
            } => {
                let dtls_parameters = serde_json::from_value(dtls_parameters).map_err(text)?;
                self.place(peer)?
                    .transport(direction)
                    .connect(WebRtcTransportRemoteParameters { dtls_parameters })
                    .await
                    .map_err(text)?;
                Ok(None)
            }
            MediaRequest::Restart { direction } => {
                let parameters = self.place(peer)?.transport(direction).restart_ice().await;
                Ok(Some(json!(parameters.map_err(text)?)))
            }
            MediaRequest::Publish {
                source,
                rtp_parameters,
                sizes,
            } => self
                .publish(peer, source, rtp_parameters, sizes)
                .await
                .map(|track| Some(json!({ "track": track }))),
            MediaRequest::Pause { source, paused } => {
                let place = self.place(peer)?;
                let may_speak = place.allowed.speak || source != Source::Microphone;
                let sending = place.sending.get_mut(&source).ok_or("nothing is sent")?;
                sending.is_paused = paused;
                set_paused(&sending.producer, paused || !may_speak)
                    .await
                    .map_err(text)?;
                Ok(None)
            }
            MediaRequest::Unpublish { source } => {
                self.stop_sending(peer, source).await;
                Ok(None)
            }
            MediaRequest::Watch { track, size } => {
                self.watch(peer, &track, size).await?;
                Ok(None)
            }
            MediaRequest::Drawing { track } => {
                let place = self.place(peer)?;
                let getting = place.getting.get(&track).ok_or("it is not watched")?;
                if !getting.source.is_audio() {
                    getting.consumer.resume().await.map_err(text)?;
                }
                Ok(None)
            }
            MediaRequest::Unwatch { track } => {
                self.place(peer)?.getting.remove(&track);
                self.update_wanted(&track).await;
                Ok(None)
            }
        }
    }

    fn place(&mut self, peer: Peer) -> Result<&mut Place, Refusal> {
        self.places
            .get_mut(&peer)
            .ok_or_else(|| "nobody is there".to_owned())
    }

    fn tracks_of_others(&self, peer: Peer) -> impl Iterator<Item = (Source, String)> + '_ {
        self.places
            .iter()
            .filter(move |(other, _)| **other != peer)
            .flat_map(|(_, place)| &place.sending)
            .map(|(source, sending)| (*source, sending.producer.id().to_string()))
    }

    async fn publish(
        &mut self,
        peer: Peer,
        source: Source,
        rtp_parameters: Value,
        sizes: Vec<u32>,
    ) -> Result<String, Refusal> {
        let allowed = self.place(peer)?.allowed;
        if source != Source::Microphone && !allowed.may_send(source) {
            return Err(format!("{source:?} is not allowed"));
        }
        self.stop_sending(peer, source).await;

        let kind = if source.is_audio() {
            MediaKind::Audio
        } else {
            MediaKind::Video
        };
        let mut parameters: RtpParameters = serde_json::from_value(rtp_parameters).map_err(text)?;
        // A browser names itself only beside sound. mediasoup makes a name up where there
        // is none, but takes an empty one, for everything that is sent after it too.
        parameters.rtcp.cname = parameters.rtcp.cname.filter(|name| !name.is_empty());
        // mediasoup takes the word of whoever says what it is.
        let is_audio = |codec| matches!(codec, &RtpCodecParameters::Audio { .. });
        if parameters
            .codecs
            .iter()
            .any(|codec| is_audio(codec) != source.is_audio())
        {
            return Err(format!("{source:?} cannot be encoded like that"));
        }
        let mut options = ProducerOptions::new(kind, parameters);
        options.paused = !allowed.may_send(source);
        options.key_frame_request_delay = KEY_FRAME_DELAY;

        let place = self.place(peer)?;
        let producer = place.send.produce(options).await.map_err(text)?;
        self.add_track(peer, source, producer, sizes).await
    }

    /// Tells everybody of something new, and lets them hear it if it is a microphone.
    async fn add_track(
        &mut self,
        peer: Peer,
        source: Source,
        producer: Producer,
        sizes: Vec<u32>,
    ) -> Result<String, Refusal> {
        let track = producer.id().to_string();
        let place = self.place(peer)?;
        place.sending.insert(
            source,
            Sending {
                producer,
                sizes,
                is_paused: false,
                wanted: None,
                watchers: Vec::new(),
            },
        );
        let added = MediaEvent::TrackAdded {
            track: Track {
                track: track.clone(),
                user_id: place.user_id,
                source,
            },
        };

        let others: Vec<_> = self.others(peer);
        for other in others {
            self.tell(other, added.clone()).await;
            let listens = self
                .places
                .get(&other)
                .is_some_and(|place| place.plays.is_some());
            if source == Source::Microphone && listens {
                log(self.send_to(other, &track, 0).await);
            }
        }
        if !source.is_audio() {
            self.tell(peer, MediaEvent::Wanted { source, size: None })
                .await;
        }
        Ok(track)
    }

    async fn stop_sending(&mut self, peer: Peer, source: Source) {
        let stopped = self
            .places
            .get_mut(&peer)
            .and_then(|place| place.sending.remove(&source));
        if let Some(sending) = stopped {
            let track = sending.producer.id().to_string();
            // Also to whoever sent it, who did not always ask for it.
            self.tell(
                peer,
                MediaEvent::TrackRemoved {
                    track: track.clone(),
                },
            )
            .await;
            self.forget_track(&track).await;
        }
    }

    /// Something is not sent any more.
    async fn forget_track(&mut self, track: &str) {
        let peers: Vec<_> = self.places.keys().copied().collect();
        for peer in peers {
            let is_sender = self.places.get_mut(&peer).is_some_and(|place| {
                place.getting.remove(track);
                place
                    .sending
                    .values()
                    .any(|sending| sending.producer.id().to_string() == track)
            });
            if !is_sender {
                self.tell(
                    peer,
                    MediaEvent::TrackRemoved {
                        track: track.to_owned(),
                    },
                )
                .await;
            }
        }
    }

    async fn watch(&mut self, peer: Peer, track: &str, size: u32) -> Result<(), Refusal> {
        let (_, sending) = self.sender_of(track).ok_or("it is not sent any more")?;
        let layer = layer_for(&sending.sizes, size);

        let place = self.place(peer)?;
        let is_small = place.steady.is_small();
        if let Some(getting) = place.getting.get_mut(track) {
            if getting.size != layer {
                getting.size = layer;
                getting.prefer(is_small).await?;
            }
        } else {
            self.send_to(peer, track, layer).await?;
        }
        self.update_wanted(track).await;
        Ok(())
    }

    /// Starts to send a track to somebody. A picture waits until they can draw it, so
    /// that they do not miss the first whole one.
    async fn send_to(&mut self, peer: Peer, track: &str, layer: u8) -> Result<(), Refusal> {
        let (source, sending) = self.sender_of(track).ok_or("it is not sent any more")?;
        let producer_id = sending.producer.id();

        let place = self.places.get(&peer).ok_or("nobody is there")?;
        if place.getting.contains_key(track) {
            return Ok(());
        }
        let plays = place.plays.clone().ok_or("it did not say what it plays")?;
        if !self.router.can_consume(&producer_id, &plays) {
            self.tell_unplayable(track, source).await;
            return Err(format!("it cannot play {source:?} of somebody"));
        }

        let mut options = ConsumerOptions::new(producer_id, plays);
        options.paused = !source.is_audio() || !place.allowed.hear;
        let is_small = place.steady.is_small();
        options.preferred_layers =
            (!source.is_audio()).then(|| layers(size_now(source, layer, is_small)));
        let consumer = place.receive.consume(options).await.map_err(text)?;
        if !source.is_audio() {
            let priority = if source == Source::Screen {
                SCREEN_PRIORITY
            } else {
                CAMERA_PRIORITY
            };
            consumer.set_priority(priority).await.map_err(text)?;
        }

        let event = MediaEvent::Receiving {
            track: track.to_owned(),
            id: consumer.id().to_string(),
            rtp_parameters: json!(consumer.rtp_parameters()),
        };
        self.place(peer)?.getting.insert(
            track.to_owned(),
            Getting {
                consumer,
                source,
                size: layer,
            },
        );
        self.tell(peer, event).await;
        Ok(())
    }

    /// Asks whoever sends a picture for a codec that somebody else can play too.
    async fn tell_unplayable(&mut self, track: &str, source: Source) {
        let is_sender = |place: &Place| {
            place
                .sending
                .values()
                .any(|sending| sending.producer.id().to_string() == track)
        };
        let sender = self.places.iter().find(|(_, place)| is_sender(place));
        if let Some((peer, _)) = sender.filter(|_| !source.is_audio()) {
            self.tell(*peer, MediaEvent::Unplayable { source }).await;
        }
    }

    /// Tells whoever sends something who watches it, and how large they want a picture.
    async fn update_wanted(&mut self, track: &str) {
        let (mut watchers, sizes): (Vec<_>, Vec<_>) = self
            .places
            .values()
            .filter_map(|place| Some((place.user_id, place.getting.get(track)?.size)))
            .unzip();
        watchers.sort_unstable();
        let wanted = sizes.into_iter().max();
        let changed = self.places.iter_mut().find_map(|(peer, place)| {
            let (source, sending) = place
                .sending
                .iter_mut()
                .find(|(_, sending)| sending.producer.id().to_string() == track)?;
            let source = *source;
            let mut events = Vec::new();
            if !source.is_audio() && sending.wanted != wanted {
                sending.wanted = wanted;
                events.push(MediaEvent::Wanted {
                    source,
                    size: wanted,
                });
            }
            // Everybody hears a microphone, which is nothing to tell.
            if source != Source::Microphone && sending.watchers != watchers {
                sending.watchers.clone_from(&watchers);
                events.push(MediaEvent::Watched {
                    source,
                    by: watchers.clone(),
                });
            }
            Some((*peer, events))
        });

        if let Some((peer, events)) = changed {
            for event in events {
                self.tell(peer, event).await;
            }
        }
    }

    fn sender_of(&self, track: &str) -> Option<(Source, &Sending)> {
        self.places
            .values()
            .flat_map(|place| &place.sending)
            .find(|(_, sending)| sending.producer.id().to_string() == track)
            .map(|(source, sending)| (*source, sending))
    }

    fn others(&self, peer: Peer) -> Vec<Peer> {
        self.places
            .keys()
            .copied()
            .filter(|other| *other != peer)
            .collect()
    }

    /// Takes a packet of a bot, whose microphone begins with the first one.
    async fn hear_bot(&mut self, peer: Peer, opus: &str) -> Result<(), Refusal> {
        let opus = BASE64_STANDARD.decode(opus).map_err(text)?;
        if self.place(peer)?.bot.is_none() {
            let transport = self
                .router
                .create_direct_transport(DirectTransportOptions::default())
                .await
                .map_err(text)?;
            let options = ProducerOptions::new(MediaKind::Audio, bot_parameters());
            let producer = transport.produce(options).await.map_err(text)?;
            let Producer::Direct(direct) = producer.clone() else {
                return Err("its connection is of another kind".to_owned());
            };

            self.stop_sending(peer, Source::Microphone).await;
            self.place(peer)?.bot = Some(BotSound {
                producer: direct,
                playback: Playback::default(),
                _transport: transport,
            });
            self.add_track(peer, Source::Microphone, producer, Vec::new())
                .await?;
            let allowed = self.place(peer)?.allowed;
            self.allow(peer, allowed).await;
        }

        if let Some(bot) = &mut self.place(peer)?.bot {
            bot.playback.push(opus, Instant::now());
        }
        Ok(())
    }

    fn play_sound(&mut self) {
        let now = Instant::now();
        for bot in self
            .places
            .values_mut()
            .filter_map(|place| place.bot.as_mut())
        {
            while bot.playback.next_at().is_some_and(|at| at <= now) {
                if let Some(packet) = bot.playback.pop(BOT_STREAM, OPUS_PAYLOAD_TYPE) {
                    log(bot.producer.send(packet));
                }
            }
        }
    }
}

impl Place {
    const fn transport(&self, direction: Direction) -> &WebRtcTransport {
        match direction {
            Direction::Send => &self.send,
            Direction::Receive => &self.receive,
        }
    }

    /// Looks at how their connection does, and keeps their pictures in one size if it can.
    async fn keep_steady(&mut self) -> Result<(), Refusal> {
        let Some(look) = self.look().await? else {
            return Ok(());
        };
        let (least_before, was_small) = (self.steady.least(), self.steady.is_small());
        self.steady.take(look, Instant::now());

        let (least, is_small) = (self.steady.least(), self.steady.is_small());
        if least != least_before {
            self.receive
                .set_min_outgoing_bitrate(least)
                .await
                .map_err(text)?;
        }
        if is_small != was_small {
            for getting in self.getting.values() {
                if getting.source == Source::Screen {
                    getting.prefer(is_small).await?;
                }
            }
        }
        Ok(())
    }

    /// How their connection does, if they get any picture.
    async fn look(&self) -> Result<Option<Look>, Refusal> {
        let pictures = self.getting.values().filter(|one| !one.source.is_audio());
        let mut look = None::<Look>;
        for getting in pictures {
            let look = look.get_or_insert_default();
            for stats in getting.consumer.get_stats().await.map_err(text)? {
                match stats {
                    Stats::OutboundRtp(stats) => look.sent += stats.send_bitrate,
                    Stats::RemoteInboundRtp(stats) => {
                        look.reports += stats.reports_received;
                        look.lost = look.lost.max(stats.fraction_lost);
                        look.delay = look
                            .delay
                            .into_iter()
                            .chain(stats.round_trip_time)
                            .reduce(f64::max);
                    }
                    _ => {}
                }
            }
        }
        let Some(mut look) = look else {
            return Ok(None);
        };

        for stats in self.receive.get_stats().await.map_err(text)? {
            if let Stats::Transport(stats) = stats {
                look.believed = stats.available_outgoing_bitrate.unwrap_or_default();
            }
        }
        Ok(Some(look))
    }
}

/// The smallest of the pictures that fills what is drawn, or else the largest.
fn layer_for(sizes: &[u32], drawn: u32) -> u8 {
    let last = sizes.len().saturating_sub(1);
    let layer = sizes.iter().position(|size| *size >= drawn).unwrap_or(last);
    u8::try_from(layer).unwrap_or(u8::MAX)
}

const fn layers(spatial_layer: u8) -> ConsumerLayers {
    ConsumerLayers {
        spatial_layer,
        temporal_layer: None,
    }
}

/// What a client needs to connect, with every address it may reach the server at.
fn describe(transport: &WebRtcTransport, addresses: &[String]) -> Value {
    let candidates: Vec<_> = (0..)
        .zip(addresses)
        .flat_map(|(rank, address)| {
            transport
                .ice_candidates()
                .iter()
                .cloned()
                .map(move |candidate| IceCandidate {
                    address: address.clone(),
                    priority: candidate.priority.saturating_sub(rank),
                    ..candidate
                })
        })
        .collect();

    json!({
        "id": transport.id(),
        "iceParameters": transport.ice_parameters(),
        "iceCandidates": candidates,
        "dtlsParameters": transport.dtls_parameters(),
    })
}

fn bot_parameters() -> RtpParameters {
    RtpParameters {
        codecs: vec![RtpCodecParameters::Audio {
            mime_type: MimeTypeAudio::Opus,
            payload_type: OPUS_PAYLOAD_TYPE,
            clock_rate: NonZeroU32::new(48_000).unwrap_or(NonZeroU32::MIN),
            channels: NonZeroU8::new(2).unwrap_or(NonZeroU8::MIN),
            parameters: RtpCodecParametersParameters::default(),
            rtcp_feedback: Vec::new(),
        }],
        encodings: vec![RtpEncodingParameters {
            ssrc: Some(BOT_STREAM),
            ..RtpEncodingParameters::default()
        }],
        ..RtpParameters::default()
    }
}

async fn set_paused(producer: &Producer, paused: bool) -> Result<(), RequestError> {
    if producer.paused() == paused {
        Ok(())
    } else if paused {
        producer.pause().await
    } else {
        producer.resume().await
    }
}

async fn set_paused_for(consumer: &Consumer, paused: bool) -> Result<(), RequestError> {
    if paused {
        consumer.pause().await
    } else {
        consumer.resume().await
    }
}

/// For what goes on without: the next request finds out what is broken.
fn log<E: Display>(result: Result<(), E>) {
    if let Err(error) = result {
        tracing::warn!(%error, "the media server did not do something");
    }
}

fn text(error: impl Display) -> Refusal {
    error.to_string()
}

#[cfg(test)]
mod tests;
