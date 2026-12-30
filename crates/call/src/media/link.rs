//! The two connections: whether they work, and how they are repaired.

use std::{collections::BTreeMap, time::Duration};

use serde_json::Value;
use veyvox_protocol::media::{Direction, MediaRequest, Source};

use super::{About, Media, Timer, send::Producer};
use crate::engine::{ConnectionState, Link, LinkOrder};

/// A short gap is over by itself; repairing it at once would only add another one.
const GAP: Duration = Duration::from_secs(1);
/// How long a repaired connection may take before the next attempt.
const REPAIR_TIMEOUT: Duration = Duration::from_secs(4);
const REPAIR_ATTEMPTS: u8 = 4;

/// Everything of one `ready`.
#[derive(Debug)]
pub(super) struct Connections {
    pub(super) link: Link,
    /// The server knows what this client can play.
    pub(super) is_listening: bool,
    pub(super) producers: BTreeMap<Source, Producer>,
    pub(super) last_turn: u32,
    /// Track → the size the server was asked for.
    pub(super) watching: BTreeMap<String, u32>,
    send: Health,
    receive: Health,
}

#[derive(Debug, Default)]
struct Health {
    state: ConnectionState,
    /// It worked, and does not now.
    is_lost: bool,
    /// Which attempt to repair it goes on.
    repair: Option<u8>,
}

impl Connections {
    pub(super) fn new(link: Link) -> Self {
        Self {
            link,
            is_listening: false,
            producers: BTreeMap::new(),
            last_turn: 0,
            watching: BTreeMap::new(),
            send: Health::default(),
            receive: Health::default(),
        }
    }

    pub(super) const fn is_whole(&self) -> bool {
        !self.send.is_lost && !self.receive.is_lost
    }

    const fn health(&mut self, direction: Direction) -> &mut Health {
        match direction {
            Direction::Send => &mut self.send,
            Direction::Receive => &mut self.receive,
        }
    }
}

impl Media {
    /// This device is on another network now: its old addresses may lead nowhere.
    pub fn network_changed(&mut self, now: Duration) {
        for direction in [Direction::Send, Direction::Receive] {
            let is_used = self
                .connections
                .as_mut()
                .is_some_and(|it| it.health(direction).state != ConnectionState::New);
            if is_used {
                self.repair(direction, now);
            }
        }
    }

    pub(super) fn connection_changed(
        &mut self,
        direction: Direction,
        state: ConnectionState,
        now: Duration,
    ) {
        let Some(connections) = &mut self.connections else {
            return;
        };
        let health = connections.health(direction);
        health.state = state;
        match state {
            ConnectionState::Connected => {
                health.is_lost = false;
                health.repair = None;
                self.timers.cancel(&Timer::Lost(direction));
                self.timers.cancel(&Timer::Repair(direction));
                self.update_state();
            }
            ConnectionState::Disconnected | ConnectionState::Failed => {
                health.is_lost = true;
                let grace = if state == ConnectionState::Failed {
                    Duration::ZERO
                } else {
                    GAP
                };
                self.timers.set(now + grace, Timer::Lost(direction));
                self.update_state();
            }
            ConnectionState::New | ConnectionState::Connecting | ConnectionState::Closed => {}
        }
    }

    /// Finds a new way to the server for a connection, unless that goes on already.
    /// Everything on it stays where it was.
    pub(super) fn repair(&mut self, direction: Direction, now: Duration) {
        let Some(connections) = &mut self.connections else {
            return;
        };
        let health = connections.health(direction);
        if health.repair.is_none() {
            health.repair = Some(1);
            self.ask(
                MediaRequest::Restart { direction },
                About::Restart(direction),
                now,
            );
        }
    }

    pub(super) fn repair_again(&mut self, direction: Direction, now: Duration) {
        let Some(connections) = &mut self.connections else {
            return;
        };
        let health = connections.health(direction);
        match health.repair {
            None => {}
            Some(attempt) if attempt < REPAIR_ATTEMPTS => {
                health.repair = Some(attempt + 1);
                self.ask(
                    MediaRequest::Restart { direction },
                    About::Restart(direction),
                    now,
                );
            }
            Some(_) => {
                health.repair = None;
                self.start_over(now);
            }
        }
    }

    /// The answer to the question for a new way.
    pub(super) fn may_restart(
        &mut self,
        direction: Direction,
        ice_parameters: Option<Value>,
        now: Duration,
    ) {
        match ice_parameters {
            Some(ice_parameters) => self.order(LinkOrder::Restart {
                direction,
                ice_parameters,
            }),
            None => self.repair_again(direction, now),
        }
    }

    pub(super) fn restarted(&mut self, direction: Direction, is_begun: bool, now: Duration) {
        let Some(connections) = &mut self.connections else {
            return;
        };
        let health = connections.health(direction);
        if health.repair.is_none() {
            return;
        }
        if !is_begun {
            self.repair_again(direction, now);
        } else if health.state == ConnectionState::Connected {
            health.repair = None;
        } else {
            self.timers
                .set(now + REPAIR_TIMEOUT, Timer::Repair(direction));
        }
    }
}
