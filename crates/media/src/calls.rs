//! Which worker carries which call, and what happens to the calls of one that ends.
//!
//! State alone: what is heard goes in, and what the server should know comes out.

use std::{collections::HashMap, mem, time::Duration};

use tokio::{sync::mpsc, time::Instant};
use veyvox_domain::ids::{ConversationId, UserId};
use veyvox_link::process::News;
use veyvox_protocol::media::{Allowed, FromMedia, MediaEvent, Peer, ToMedia, Workers};

/// A call whose workers ended twice within this time may be what ends them. It then
/// waits for the worker it was with, so that it does not end one after the other.
const SUSPICIOUS: Duration = Duration::from_mins(1);

/// Everything that is going on.
pub struct Calls {
    /// By position, which is also what gives a worker its port.
    workers: Vec<Worker>,
    rooms: HashMap<ConversationId, Room>,
    places: HashMap<Peer, ConversationId>,
    counted: Workers,
    events: Vec<FromMedia>,
}

/// What there is at a position.
enum Worker {
    /// Nothing, until the next one is started.
    Gone,
    /// One that does not have its port yet.
    Starting(mpsc::Sender<ToMedia>),
    /// One that carries calls.
    Available(mpsc::Sender<ToMedia>),
}

#[derive(Default)]
struct Room {
    /// Who carries it. `None` until there is a worker again.
    worker: Option<usize>,
    /// What there is to know to go on with it somewhere else.
    people: Vec<Person>,
    /// The last worker that ended with it.
    lost: Option<Lost>,
}

struct Person {
    peer: Peer,
    user_id: UserId,
    allowed: Allowed,
}

struct Lost {
    worker: usize,
    at: Instant,
    /// Whether that was the second one in a short time.
    is_suspicious: bool,
    /// Since when nobody is told that they can connect again. `None` once somebody was.
    interrupted_since: Option<Instant>,
}

impl Calls {
    pub fn new(workers: u16) -> Self {
        Self {
            workers: (0..workers).map(|_| Worker::Gone).collect(),
            rooms: HashMap::new(),
            places: HashMap::new(),
            counted: Workers {
                total: workers,
                ..Workers::default()
            },
            events: Vec::new(),
        }
    }

    /// What the server should know, since this was asked the last time.
    pub fn take_events(&mut self) -> Vec<FromMedia> {
        mem::take(&mut self.events)
    }

    /// Does what the server says.
    pub fn obey(&mut self, order: ToMedia, now: Instant) {
        let peer = order.peer();
        match order {
            ToMedia::Enter {
                room,
                user_id,
                allowed,
                ..
            } => {
                let person = Person {
                    peer,
                    user_id,
                    allowed,
                };
                return self.enter(room, person, now);
            }
            ToMedia::Allow { allowed, .. } => {
                if let Some(person) = self.person(peer) {
                    person.allowed = allowed;
                }
            }
            ToMedia::Leave { .. } | ToMedia::Ask { .. } | ToMedia::Sound { .. } => {}
        }

        let worker = self.worker_of(peer);
        if matches!(order, ToMedia::Leave { .. }) {
            self.leave(peer);
        }
        if let Some(worker) = worker {
            self.tell(worker, order, now);
        }
    }

    /// Hears what the worker at a position says, and what happens to it.
    pub fn hear(&mut self, index: usize, news: News<ToMedia, FromMedia>, now: Instant) {
        match news {
            News::Started(orders) => {
                self.workers[index] = Worker::Starting(orders);
                self.counted.starts += 1;
            }
            News::Said(FromMedia::Started) => {
                let worker = &mut self.workers[index];
                if let Worker::Starting(orders) = mem::replace(worker, Worker::Gone) {
                    *worker = Worker::Available(orders);
                }
            }
            News::Said(FromMedia::Tell { peer, event }) => {
                return self.pass_on(index, peer, event, now);
            }
            // Only this process says these.
            News::Said(FromMedia::Workers(_) | FromMedia::Recovered { .. }) => return,
            News::Ended => self.lose(index, now),
        }

        self.report();
        self.resume(now);
    }

    /// When to call [`Self::wake`], unless something else happens before.
    pub fn wakes_at(&self) -> Option<Instant> {
        self.rooms
            .values()
            .filter(|room| room.worker.is_none())
            .filter_map(|room| room.lost.as_ref())
            .filter(|lost| lost.is_suspicious)
            .map(|lost| lost.at + SUSPICIOUS)
            .min()
    }

    /// Goes on with calls that waited long enough for the worker they were with last.
    pub fn wake(&mut self, now: Instant) {
        for room in self.rooms.values_mut() {
            if let Some(lost) = &mut room.lost {
                lost.is_suspicious &= now - lost.at < SUSPICIOUS;
            }
        }
        self.resume(now);
    }

    fn enter(&mut self, id: ConversationId, person: Person, now: Instant) {
        let peer = person.peer;
        let order = person.enter(id);
        self.places.insert(peer, id);
        let room = self.rooms.entry(id).or_default();
        room.people.push(person);

        if let Some(worker) = room.worker {
            self.tell(worker, order, now);
        } else if !self.go_on(id, now) {
            // Whoever was there before knows that already.
            self.events.push(unavailable(peer));
        }
    }

    fn leave(&mut self, peer: Peer) {
        let Some(id) = self.places.remove(&peer) else {
            return;
        };
        if let Some(room) = self.rooms.get_mut(&id) {
            room.people.retain(|person| person.peer != peer);
            if room.people.is_empty() {
                self.rooms.remove(&id);
            }
        }
    }

    /// Hands on what a worker says, unless the call is not with it any more.
    fn pass_on(&mut self, index: usize, peer: Peer, event: MediaEvent, now: Instant) {
        if self.worker_of(peer) != Some(index) {
            return;
        }

        if matches!(event, MediaEvent::Ready { .. })
            && let Some(since) = self.interruption_of(peer).and_then(Option::take)
        {
            let milliseconds = u64::try_from((now - since).as_millis()).unwrap_or(u64::MAX);
            self.events.push(FromMedia::Recovered { milliseconds });
        }
        self.events.push(FromMedia::Tell { peer, event });
    }

    /// Tells a worker something. One that does not keep up with what little it is told
    /// is stuck, and dropping its link starts another one.
    fn tell(&mut self, index: usize, order: ToMedia, now: Instant) {
        let Worker::Available(orders) = &self.workers[index] else {
            return;
        };
        if orders.try_send(order).is_err() {
            tracing::error!(worker = index, "a worker does not take what it is told");
            self.lose(index, now);
            self.report();
        }
    }

    /// Goes on without the worker at a position, whose calls move to others. Does
    /// nothing if that happened already.
    fn lose(&mut self, index: usize, now: Instant) {
        if !matches!(
            mem::replace(&mut self.workers[index], Worker::Gone),
            Worker::Available(_)
        ) {
            return;
        }

        let mut lost = Vec::new();
        for (id, room) in &mut self.rooms {
            if room.worker != Some(index) {
                continue;
            }
            room.worker = None;
            let before = room.lost.take();
            room.lost = Some(Lost {
                worker: index,
                at: now,
                is_suspicious: before
                    .as_ref()
                    .is_some_and(|before| now - before.at < SUSPICIOUS),
                interrupted_since: before
                    .and_then(|before| before.interrupted_since)
                    .or(Some(now)),
            });
            lost.push(*id);
        }

        self.counted.failures += 1;
        self.counted.interrupted_calls += u64::try_from(lost.len()).unwrap_or(u64::MAX);
        tracing::warn!(worker = index, calls = lost.len(), "a worker is gone");
        for id in lost {
            if !self.go_on(id, now)
                && let Some(room) = self.rooms.get(&id)
            {
                let people = room.people.iter();
                self.events
                    .extend(people.map(|person| unavailable(person.peer)));
            }
        }
    }

    /// Goes on with calls that wait for a worker. Those that have one stay with it.
    fn resume(&mut self, now: Instant) {
        let waiting: Vec<_> = self
            .rooms
            .iter()
            .filter(|(_, room)| room.worker.is_none())
            .map(|(id, _)| *id)
            .collect();
        for id in waiting {
            self.go_on(id, now);
        }
    }

    /// Lets a worker carry a call with everybody in it, who then connect again. Returns
    /// whether there is one.
    fn go_on(&mut self, id: ConversationId, now: Instant) -> bool {
        let Some(worker) = self.choose(id, now) else {
            return false;
        };
        let Some(room) = self.rooms.get_mut(&id) else {
            return false;
        };

        room.worker = Some(worker);
        let orders: Vec<_> = room.people.iter().map(|person| person.enter(id)).collect();
        for order in orders {
            // The worker may turn out to be stuck, and the call be elsewhere already.
            if self.worker_of(order.peer()) != Some(worker) {
                break;
            }
            self.tell(worker, order, now);
        }
        true
    }

    /// The worker with the fewest people, of those that may carry this call.
    fn choose(&self, id: ConversationId, now: Instant) -> Option<usize> {
        let mut people = vec![0; self.workers.len()];
        for room in self.rooms.values() {
            if let Some(worker) = room.worker {
                people[worker] += room.people.len();
            }
        }
        let only = self
            .rooms
            .get(&id)
            .and_then(|room| room.lost.as_ref())
            .filter(|lost| lost.is_suspicious && now - lost.at < SUSPICIOUS)
            .map(|lost| lost.worker);

        (0..self.workers.len())
            .filter(|index| matches!(self.workers[*index], Worker::Available(_)))
            .filter(|index| only.is_none_or(|only| only == *index))
            .min_by_key(|index| people[*index])
    }

    fn worker_of(&self, peer: Peer) -> Option<usize> {
        self.rooms.get(self.places.get(&peer)?)?.worker
    }

    fn person(&mut self, peer: Peer) -> Option<&mut Person> {
        let room = self.rooms.get_mut(self.places.get(&peer)?)?;
        room.people.iter_mut().find(|person| person.peer == peer)
    }

    fn interruption_of(&mut self, peer: Peer) -> Option<&mut Option<Instant>> {
        let room = self.rooms.get_mut(self.places.get(&peer)?)?;
        Some(&mut room.lost.as_mut()?.interrupted_since)
    }

    fn report(&mut self) {
        let available = self
            .workers
            .iter()
            .filter(|worker| matches!(worker, Worker::Available(_)))
            .count();
        self.counted.available = u16::try_from(available).unwrap_or(u16::MAX);
        self.events.push(FromMedia::Workers(self.counted));
    }
}

impl Person {
    const fn enter(&self, room: ConversationId) -> ToMedia {
        ToMedia::Enter {
            peer: self.peer,
            room,
            user_id: self.user_id,
            allowed: self.allowed,
        }
    }
}

const fn unavailable(peer: Peer) -> FromMedia {
    FromMedia::Tell {
        peer,
        event: MediaEvent::Unavailable,
    }
}

#[cfg(test)]
mod tests;
