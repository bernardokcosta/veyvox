//! Sound and pictures of one call: what this client sends, what it gets, and the two
//! connections that carry it.
//!
//! What should be sent and watched is kept apart from what is at the moment. Whenever the
//! server starts over (`ready`), or the engine does, everything that should be is set up
//! again, and nobody else has to know.
//!
//! Nothing here waits, reads a clock or talks to anybody. What happens is told to
//! [`Media`], and what is to be done is taken from it.

mod link;
mod receive;
mod send;
#[cfg(test)]
mod tests;

use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    time::Duration,
};

use serde_json::Value;
use veyvox_domain::ids::UserId;
use veyvox_protocol::media::{Direction, MediaEvent, MediaRequest, Source, Track};

use crate::{
    asks::{Asks, NoAnswer},
    engine::{Codec, Link, LinkNews, LinkOrder, Outgoing},
    timers::Timers,
};

use link::Connections;

/// How long the server is given to start over before it is asked again.
const START_OVER_DELAYS: [Duration; 5] = [
    Duration::ZERO,
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(10),
    Duration::from_secs(30),
];
/// How long a start has to last to be a good one: the next that is needed comes at once.
const GOOD_START: Duration = Duration::from_secs(20);

/// How the media of a call does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MediaState {
    /// Nothing came yet.
    #[default]
    Starting,
    /// Everything works.
    Connected,
    /// A connection broke and is being repaired. Sound may still arrive over the other.
    Reconnecting,
    /// The media program does not run. The server says when it does again.
    Unavailable,
    /// The call is over.
    Closed,
}

/// Something others send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteTrack {
    /// What, and whose.
    pub track: Track,
    /// Whether it arrives. It does not while it is not watched.
    pub is_here: bool,
}

/// Why something is not sent any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    /// The server does not take it, for example because it is not allowed now.
    Refused,
    /// The engine cannot send it.
    Failed,
}

/// What is to be done.
#[derive(Debug, Clone, PartialEq)]
pub enum MediaAction {
    /// Ask the server something. If there is no connection to it, the question waits, in
    /// order, until there is; it is dropped when a new `ready` comes.
    Ask {
        /// The number of the question.
        id: u32,
        /// The question.
        request: MediaRequest,
    },
    /// Ask the server for a new start: its answer is another `ready`.
    StartOver,
    /// Tell the engine.
    Order {
        /// Which start of the media it belongs to.
        link: Link,
        /// What.
        order: LinkOrder,
    },
    /// The state is another one.
    StateChanged(MediaState),
    /// What is sent, what others send, or what arrives of it changed.
    TracksChanged,
    /// Something is not sent any more, and nobody here ended it.
    Ended {
        /// What.
        source: Source,
        /// Why.
        why: Ended,
    },
    /// Somebody who wants to see something cannot play the codec it is sent with.
    Unplayable(Source),
    /// Who watches what this client sends.
    Watched {
        /// What.
        source: Source,
        /// By whom.
        by: Vec<UserId>,
    },
}

/// What a question to the server is about.
#[derive(Debug, Clone, PartialEq, Eq)]
enum About {
    Listen,
    /// The engine asked, with a ticket. The source is what it publishes, if it does.
    Engine {
        ticket: u32,
        publishes: Option<Source>,
    },
    Restart(Direction),
    Unpublish,
    Watch {
        track: String,
        size: u32,
        /// What was asked for before.
        before: Option<u32>,
        attempt: u8,
    },
    /// Nothing depends on the answer.
    Nothing,
}

/// What is to be done later.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Timer {
    StartOver,
    /// The present start is a good one.
    Started,
    /// The microphone was muted for long enough to stop its encoder.
    Silent,
    /// A connection was away for longer than a gap.
    Lost(Direction),
    /// A repair took too long.
    Repair(Direction),
    /// A size of a picture was unwanted for long enough.
    Unwanted(Source),
    WatchAgain {
        track: String,
        attempt: u8,
    },
}

/// The media of one call.
#[derive(Debug, Default)]
pub struct Media {
    state: MediaState,
    actions: VecDeque<MediaAction>,
    asks: Asks<About>,
    timers: Timers<Timer>,
    connections: Option<Connections>,
    last_link: Link,
    start_overs: usize,
    outgoing: BTreeMap<Source, Sending>,
    remote: BTreeMap<String, RemoteTrack>,
    /// How large everything that is watched is drawn.
    watched: HashMap<(UserId, Source), u32>,
    /// What pictures can be sent with, as the engine said last.
    sends: Vec<Codec>,
    is_muted: bool,
    is_silent: bool,
}

/// Something that should be sent.
#[derive(Debug)]
struct Sending {
    outgoing: Outgoing,
    /// It was sent once, so the engine and the server can do it.
    is_proven: bool,
}

impl Media {
    /// How it does.
    #[must_use]
    pub const fn state(&self) -> MediaState {
        self.state
    }

    /// What others send.
    pub fn tracks(&self) -> impl Iterator<Item = &RemoteTrack> {
        self.remote.values()
    }

    /// Whether something should be sent, also if it does not go out at this moment.
    #[must_use]
    pub fn sends(&self, source: Source) -> bool {
        self.outgoing.contains_key(&source)
    }

    /// Whether pictures can be sent with this codec. `false` until the connection is ready.
    #[must_use]
    pub fn can_send(&self, codec: Codec) -> bool {
        self.sends.contains(&codec)
    }

    /// The next thing to do.
    pub fn next_action(&mut self) -> Option<MediaAction> {
        self.actions.pop_front()
    }

    /// When [`wake`](Self::wake) is to be called at the latest.
    #[must_use]
    pub fn next_timer(&self) -> Option<Duration> {
        [self.timers.next(), self.asks.next()]
            .into_iter()
            .flatten()
            .min()
    }

    /// Does what is due.
    pub fn wake(&mut self, now: Duration) {
        while let Some(about) = self.asks.overdue(now) {
            self.answered(about, Err(NoAnswer::Missing), now);
        }
        while let Some(timer) = self.timers.take(now) {
            self.due(timer, now);
        }
    }

    /// Something the server says about media.
    pub fn told(&mut self, event: MediaEvent, now: Duration) {
        if self.state == MediaState::Closed {
            return;
        }
        match event {
            MediaEvent::Ready {
                rtp_capabilities,
                send,
                receive,
                tracks,
            } => self.start(rtp_capabilities, send, receive, tracks),
            MediaEvent::Answer { id, data, error } => {
                if let Some((about, answer)) = self.asks.answer(id, data, error) {
                    self.answered(about, answer, now);
                }
            }
            MediaEvent::TrackAdded { track } => {
                let id = track.track.clone();
                self.remote.insert(
                    id.clone(),
                    RemoteTrack {
                        track,
                        is_here: false,
                    },
                );
                self.actions.push_back(MediaAction::TracksChanged);
                self.update_watch(&id, 1, now);
            }
            MediaEvent::TrackRemoved { track } => self.removed(&track),
            MediaEvent::Receiving {
                track,
                id,
                rtp_parameters,
            } => self.receive(track, id, rtp_parameters),
            MediaEvent::Wanted { source, size } => self.set_wanted(source, size, now),
            MediaEvent::Watched { source, by } => {
                self.actions.push_back(MediaAction::Watched { source, by });
            }
            MediaEvent::Unplayable { source } => {
                self.actions.push_back(MediaAction::Unplayable(source));
            }
            MediaEvent::Unavailable => {
                self.timers.cancel(&Timer::StartOver);
                self.drop_connections();
                self.actions.push_back(MediaAction::TracksChanged);
                self.set_state(MediaState::Unavailable);
            }
        }
    }

    /// Something the engine says about a link.
    pub fn heard(&mut self, link: Link, news: LinkNews, now: Duration) {
        if self.connections.as_ref().map(|it| it.link) != Some(link) {
            return;
        }
        match news {
            LinkNews::Opened {
                capabilities,
                sends,
            } => {
                self.sends = sends;
                let listen = MediaRequest::Listen {
                    rtp_capabilities: capabilities,
                };
                self.ask(listen, About::Listen, now);
            }
            LinkNews::NotOpened { error } => {
                tracing::warn!(error, "the media connection could not start");
                self.start_over(now);
            }
            LinkNews::Ask { ticket, request } => {
                let publishes = match &request {
                    MediaRequest::Publish { source, .. } => Some(*source),
                    _ => None,
                };
                self.ask(request, About::Engine { ticket, publishes }, now);
            }
            LinkNews::State { direction, state } => self.connection_changed(direction, state, now),
            LinkNews::Restarted {
                direction,
                is_begun,
            } => self.restarted(direction, is_begun, now),
            LinkNews::Sent { source, turn } => self.sent(source, turn, now),
            LinkNews::NotSent {
                source,
                turn,
                error,
            } => self.not_sent(source, turn, &error, now),
            LinkNews::Received { track } => self.received(&track, now),
            LinkNews::NotReceived { track, error } => {
                tracing::warn!(track, error, "something cannot be played");
            }
        }
    }

    /// The engine ended, and with it everything it carried. [`Self::restart`] goes on.
    pub fn engine_ended(&mut self) {
        if matches!(self.state, MediaState::Closed | MediaState::Unavailable) {
            return;
        }
        self.timers.cancel(&Timer::StartOver);
        self.drop_connections();
        self.actions.push_back(MediaAction::TracksChanged);
        if self.state != MediaState::Starting {
            self.set_state(MediaState::Reconnecting);
        }
    }

    /// The engine runs again: asks the server for a new start.
    pub fn restart(&mut self, now: Duration) {
        if matches!(self.state, MediaState::Closed | MediaState::Unavailable) {
            return;
        }
        self.start_overs = 0;
        self.start_over(now);
    }

    /// Whether there is a connection to the server at the moment. Media goes on without.
    pub fn set_online(&mut self, is_online: bool, now: Duration) {
        self.asks.set_online(is_online, now);
    }

    /// Ends everything.
    pub fn close(&mut self) {
        if self.state == MediaState::Closed {
            return;
        }
        self.drop_connections();
        self.timers = Timers::default();
        self.outgoing.clear();
        self.watched.clear();
        self.set_state(MediaState::Closed);
    }

    fn start(&mut self, capabilities: Value, send: Value, receive: Value, tracks: Vec<Track>) {
        self.timers.cancel(&Timer::StartOver);
        self.drop_connections();
        if self.state != MediaState::Starting {
            self.set_state(MediaState::Reconnecting);
        }
        for track in tracks {
            self.remote.insert(
                track.track.clone(),
                RemoteTrack {
                    track,
                    is_here: false,
                },
            );
        }
        self.last_link = self.last_link.wrapping_add(1);
        self.connections = Some(Connections::new(self.last_link));
        self.order(LinkOrder::Open {
            capabilities,
            send,
            receive,
        });
    }

    fn listening(&mut self, now: Duration) {
        let Some(connections) = &mut self.connections else {
            return;
        };
        connections.is_listening = true;
        self.timers.set(now + GOOD_START, Timer::Started);
        self.update_state();
        self.actions.push_back(MediaAction::TracksChanged);

        let tracks = self.remote.keys().cloned().collect::<Vec<_>>();
        for track in tracks {
            self.update_watch(&track, 1, now);
        }
        let sources = self.outgoing.keys().copied().collect::<Vec<_>>();
        for source in sources {
            self.send(source);
        }
    }

    fn drop_connections(&mut self) {
        if self.connections.is_some() {
            self.order(LinkOrder::Close);
        }
        self.connections = None;
        self.asks.clear();
        self.remote.clear();
        // These two are about what should be, not about a connection.
        self.timers
            .keep(|timer| matches!(timer, Timer::StartOver | Timer::Silent));
    }

    /// For when a connection cannot be repaired.
    fn start_over(&mut self, now: Duration) {
        let last = START_OVER_DELAYS.len() - 1;
        let delay = START_OVER_DELAYS[self.start_overs.min(last)];
        self.set_state(MediaState::Reconnecting);
        self.timers.cancel(&Timer::Started);
        self.timers.set(now + delay, Timer::StartOver);
    }

    fn set_state(&mut self, state: MediaState) {
        if self.state != state {
            self.state = state;
            self.actions.push_back(MediaAction::StateChanged(state));
        }
    }

    fn update_state(&mut self) {
        let Some(connections) = &self.connections else {
            return;
        };
        if connections.is_listening {
            self.set_state(if connections.is_whole() {
                MediaState::Connected
            } else {
                MediaState::Reconnecting
            });
        }
    }

    fn ask(&mut self, request: MediaRequest, about: About, now: Duration) {
        let id = self.asks.ask(about, now);
        self.actions.push_back(MediaAction::Ask { id, request });
    }

    /// Tells the engine something about the present link.
    fn order(&mut self, order: LinkOrder) {
        if let Some(Connections { link, .. }) = self.connections {
            self.actions.push_back(MediaAction::Order { link, order });
        }
    }

    fn answered(&mut self, about: About, answer: Result<Value, NoAnswer>, now: Duration) {
        match about {
            About::Listen => match answer {
                Ok(_) => self.listening(now),
                Err(error) => {
                    tracing::warn!(?error, "the server did not let this client listen");
                    self.start_over(now);
                }
            },
            About::Engine { ticket, publishes } => {
                self.engine_answered(ticket, publishes, answer, now);
            }
            About::Restart(direction) => self.may_restart(direction, answer.ok(), now),
            About::Unpublish => {
                // Others would go on seeing its last picture.
                if answer == Err(NoAnswer::Missing) {
                    self.start_over(now);
                }
            }
            About::Watch {
                track,
                size,
                before,
                attempt,
            } => {
                if let Err(error) = answer {
                    tracing::warn!(?error, "could not watch somebody");
                    self.not_watched(track, size, before, attempt, now);
                }
            }
            About::Nothing => {
                if let Err(error) = answer {
                    tracing::warn!(?error, "the server refused something about media");
                }
            }
        }
    }

    fn engine_answered(
        &mut self,
        ticket: u32,
        publishes: Option<Source>,
        answer: Result<Value, NoAnswer>,
        now: Duration,
    ) {
        self.order(match &answer {
            Ok(data) => LinkOrder::Answer {
                ticket,
                data: data.clone(),
            },
            Err(_) => LinkOrder::NoAnswer { ticket },
        });
        match (publishes, answer) {
            (Some(source), Ok(data)) => self.published(source, &data),
            (Some(source), Err(NoAnswer::Refused(error))) => {
                tracing::warn!(?source, error, "the server does not take it");
                self.give_up(source, Ended::Refused);
            }
            (None, Ok(_)) => {}
            (None, Err(NoAnswer::Refused(error))) => {
                tracing::warn!(error, "the server refused a connection");
                self.start_over(now);
            }
            (publishes, Err(NoAnswer::Missing)) => {
                // It goes out with the next connection.
                if let Some(source) = publishes {
                    self.stop(source);
                }
                self.start_over(now);
            }
        }
    }

    fn due(&mut self, timer: Timer, now: Duration) {
        match timer {
            Timer::StartOver => {
                // Its answer is a `ready`, which stops this timer. Without one it asks again.
                self.start_overs += 1;
                self.actions.push_back(MediaAction::StartOver);
                self.start_over(now);
            }
            Timer::Started => self.start_overs = 0,
            Timer::Silent => {
                self.is_silent = true;
                self.tune(Source::Microphone);
            }
            Timer::Lost(direction) => self.repair(direction, now),
            Timer::Repair(direction) => self.repair_again(direction, now),
            Timer::Unwanted(source) => self.apply_wanted(source),
            Timer::WatchAgain { track, attempt } => self.update_watch(&track, attempt, now),
        }
    }
}
