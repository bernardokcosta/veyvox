//! What this client sends.

use std::time::Duration;

use serde_json::Value;
use veyvox_protocol::media::{MediaRequest, Source};

use super::{About, Ended, Media, MediaAction, MediaState, Sending, Timer};
use crate::engine::{Keep, Layer, LinkOrder, Outgoing};

/// How long a picture nobody wants any more is still sent. Somebody who resizes a window
/// must not stop and start encoders.
const UNWANTED_GRACE: Duration = Duration::from_secs(3);
/// A muted microphone sends nothing after this long. Before that it sends silence, so that
/// talking again starts at once.
const SILENT_AFTER: Duration = Duration::from_secs(2);

/// Something that is sent over the present connection.
#[derive(Debug)]
pub(super) struct Producer {
    /// The order it was sent with.
    turn: u32,
    /// The id of its track, once the server gave one.
    track: Option<String>,
    is_sent: bool,
    /// The largest layer that somebody wants, if the server said so already.
    #[expect(clippy::option_option, reason = "nobody wanting any is an answer too")]
    wanted: Option<Option<u8>>,
    /// The largest layer that is encoded.
    largest: Option<u8>,
}

impl Media {
    /// Sends something from now on, instead of what was sent as this source before. It
    /// goes out as soon as there is a connection.
    pub fn publish(&mut self, source: Source, outgoing: Outgoing) {
        if self.state == MediaState::Closed {
            return;
        }
        self.outgoing.insert(
            source,
            Sending {
                outgoing,
                is_proven: false,
            },
        );
        self.actions.push_back(MediaAction::TracksChanged);
        self.send(source);
    }

    /// Changes how good something is while it is sent. The number of layers stays.
    pub fn set_quality(&mut self, source: Source, layers: Vec<Layer>, keep: Keep) {
        if let Some(sending) = self.outgoing.get_mut(&source) {
            sending.outgoing.layers = layers;
            sending.outgoing.keep = keep;
            self.tune(source);
        }
    }

    /// Sends something no more.
    pub fn unpublish(&mut self, source: Source, now: Duration) {
        if self.outgoing.remove(&source).is_none() {
            return;
        }
        self.actions.push_back(MediaAction::TracksChanged);
        if self.stop(source) {
            self.ask(MediaRequest::Unpublish { source }, About::Unpublish, now);
        }
    }

    /// The microphone is silenced by the engine at once. Here it only stops being encoded
    /// after a while, and goes on without a delay.
    pub fn set_muted(&mut self, is_muted: bool, now: Duration) {
        if self.is_muted == is_muted {
            return;
        }
        self.is_muted = is_muted;
        if is_muted {
            self.timers.set(now + SILENT_AFTER, Timer::Silent);
            return;
        }
        self.timers.cancel(&Timer::Silent);
        if self.is_silent {
            self.is_silent = false;
            self.tune(Source::Microphone);
        }
    }

    pub(super) fn send(&mut self, source: Source) {
        let (Some(connections), Some(sending)) =
            (&mut self.connections, self.outgoing.get(&source))
        else {
            return;
        };
        if !connections.is_listening {
            return;
        }
        connections.last_turn = connections.last_turn.wrapping_add(1);
        let turn = connections.last_turn;
        connections.producers.insert(
            source,
            Producer {
                turn,
                track: None,
                is_sent: false,
                wanted: None,
                largest: None,
            },
        );
        self.timers.cancel(&Timer::Unwanted(source));
        let outgoing = sending.outgoing.clone();
        self.order(LinkOrder::Send {
            source,
            turn,
            outgoing,
        });
    }

    /// The server has it, by this id.
    pub(super) fn published(&mut self, source: Source, data: &Value) {
        let track = data.get("track").and_then(Value::as_str);
        if let Some(producer) = self.producer(source) {
            producer.track = track.map(str::to_owned);
        }
    }

    pub(super) fn sent(&mut self, source: Source, turn: u32, now: Duration) {
        let Some(sending) = self.outgoing.get_mut(&source) else {
            return;
        };
        let count = sending.outgoing.layers.len();
        let Some(producer) = self
            .connections
            .as_mut()
            .and_then(|it| it.producers.get_mut(&source))
            .filter(|it| it.turn == turn)
        else {
            return;
        };
        sending.is_proven = true;
        producer.is_sent = true;
        producer.largest = count
            .checked_sub(1)
            .and_then(|last| u8::try_from(last).ok());
        self.tune(source);
        // The server may have said that nobody looks before it said that it has it.
        self.follow_wanted(source, now);
    }

    pub(super) fn not_sent(&mut self, source: Source, turn: u32, error: &str, now: Duration) {
        let is_current = self.producer(source).is_some_and(|it| it.turn == turn);
        let Some(sending) = self.outgoing.get(&source).filter(|_| is_current) else {
            return;
        };
        tracing::warn!(?source, error, "could not send it");
        if sending.is_proven {
            self.start_over(now);
        } else {
            self.give_up(source, Ended::Failed);
        }
    }

    /// Brings what the encoder does in line with what it should do.
    pub(super) fn tune(&mut self, source: Source) {
        let is_silent = self.is_silent && source == Source::Microphone;
        let (Some(sending), Some(producer)) = (
            self.outgoing.get(&source),
            self.connections
                .as_ref()
                .and_then(|it| it.producers.get(&source)),
        ) else {
            return;
        };
        if producer.is_sent {
            let order = LinkOrder::Tune {
                source,
                layers: sending.outgoing.layers.clone(),
                largest: producer.largest.filter(|_| !is_silent),
                keep: sending.outgoing.keep,
            };
            self.order(order);
        }
    }

    pub(super) fn set_wanted(&mut self, source: Source, size: Option<u8>, now: Duration) {
        if let Some(producer) = self.producer(source) {
            producer.wanted = Some(size);
            self.follow_wanted(source, now);
        }
    }

    /// More at once, less only after a while.
    fn follow_wanted(&mut self, source: Source, now: Duration) {
        let Some(producer) = self.producer(source) else {
            return;
        };
        match producer.wanted {
            Some(wanted) if producer.is_sent && wanted < producer.largest => {
                self.timers
                    .set(now + UNWANTED_GRACE, Timer::Unwanted(source));
            }
            _ => {
                self.timers.cancel(&Timer::Unwanted(source));
                self.apply_wanted(source);
            }
        }
    }

    pub(super) fn apply_wanted(&mut self, source: Source) {
        let Some(producer) = self.producer(source).filter(|it| it.is_sent) else {
            return;
        };
        if let Some(wanted) = producer.wanted
            && wanted != producer.largest
        {
            producer.largest = wanted;
            self.tune(source);
        }
    }

    /// The server took a track away. True if it was one of this client.
    pub(super) fn own_removed(&mut self, track: &str) -> bool {
        let own = self.connections.as_ref().and_then(|connections| {
            let mut producers = connections.producers.iter();
            producers.find(|(_, producer)| producer.track.as_deref() == Some(track))
        });
        let Some((&source, _)) = own else {
            return false;
        };
        self.give_up(source, Ended::Refused);
        true
    }

    pub(super) fn give_up(&mut self, source: Source, why: Ended) {
        self.stop(source);
        if self.outgoing.remove(&source).is_some() {
            self.actions.push_back(MediaAction::TracksChanged);
            self.actions.push_back(MediaAction::Ended { source, why });
        }
    }

    /// Ends it at the engine. False if it was not sent.
    pub(super) fn stop(&mut self, source: Source) -> bool {
        self.timers.cancel(&Timer::Unwanted(source));
        let is_there = self
            .connections
            .as_mut()
            .is_some_and(|it| it.producers.remove(&source).is_some());
        if is_there {
            self.order(LinkOrder::Stop { source });
        }
        is_there
    }

    fn producer(&mut self, source: Source) -> Option<&mut Producer> {
        self.connections.as_mut()?.producers.get_mut(&source)
    }
}
