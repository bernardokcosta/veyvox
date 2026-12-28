//! What waits to be sent, and what is on its way.
//!
//! There is one for the whole server, which bounds the work however many people a
//! message reaches and however slow a push service is. It is in memory: what is lost
//! with it is a notification and never a message.

use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use veyvox_domain::ids::UserId;

const MAX_ON_THEIR_WAY: usize = 16;
/// So that the browsers of one account cannot take every place.
const MAX_FOR_ONE: usize = 2;
const MAX_WAITING: usize = 2000;
/// How long a browser that could not be reached is left alone, twice as long after
/// each time in a row.
const FIRST_PAUSE: Duration = Duration::from_mins(1);
const LONGEST_PAUSE: Duration = Duration::from_hours(1);

/// How a service handles a notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Delivery {
    /// How long the service keeps it while the browser is not there.
    pub lifetime: Duration,
    /// Whether it may wake the device.
    pub is_urgent: bool,
    /// Whether it replaces an older one about the same that was not delivered.
    pub replaces: bool,
}

/// What browsers are told.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Notification {
    /// What it is about. A newer one about the same takes its place.
    pub tag: String,
    /// The JSON the service worker of the client reads.
    pub json: String,
    pub delivery: Delivery,
}

/// A browser that wants to be told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Subscription {
    pub user_id: UserId,
    pub endpoint: String,
    pub p256dh: String,
    pub auth: String,
}

/// A notification for one browser.
#[derive(Debug, Clone)]
pub(super) struct Job {
    pub to: Subscription,
    pub notification: Arc<Notification>,
    queued_at: Instant,
}

impl Job {
    /// Whether it waited so long that it has nothing left to say.
    pub(super) fn is_stale(&self) -> bool {
        self.queued_at.elapsed() > self.notification.delivery.lifetime
    }
}

#[derive(Debug, Clone, Copy)]
struct Pause {
    failures: u32,
    until: Instant,
}

#[derive(Default)]
struct State {
    waiting: VecDeque<Job>,
    on_their_way: HashMap<UserId, usize>,
    paused: HashMap<String, Pause>,
}

/// See the module.
#[derive(Default)]
pub(super) struct Outbox(Mutex<State>);

impl Outbox {
    /// Adds a notification for these browsers, except those that are left alone.
    pub(super) fn put(&self, to: Vec<Subscription>, notification: &Arc<Notification>) {
        let now = Instant::now();
        let mut state = self.0.lock();
        // A pause is remembered after its end, so that the next one is longer.
        state
            .paused
            .retain(|_, pause| pause.until + LONGEST_PAUSE > now);

        for to in to {
            let is_paused = |pause: &Pause| pause.until > now;
            if state.paused.get(&to.endpoint).is_some_and(is_paused) {
                continue;
            }
            if state.waiting.len() >= MAX_WAITING {
                tracing::warn!("too many notifications wait to be pushed; the rest are dropped");
                return;
            }
            state.waiting.push_back(Job {
                to,
                notification: Arc::clone(notification),
                queued_at: now,
            });
        }
    }

    /// Takes the next one that may be sent now. Whoever takes one calls
    /// [`Outbox::done`] after.
    pub(super) fn take(&self) -> Option<Job> {
        let mut state = self.0.lock();
        if state.on_their_way.values().sum::<usize>() >= MAX_ON_THEIR_WAY {
            return None;
        }

        let has_place = |job: &Job| {
            state
                .on_their_way
                .get(&job.to.user_id)
                .is_none_or(|count| *count < MAX_FOR_ONE)
        };
        let next = state.waiting.iter().position(has_place)?;
        let job = state.waiting.remove(next)?;
        *state.on_their_way.entry(job.to.user_id).or_default() += 1;
        Some(job)
    }

    /// Makes room for the next one.
    pub(super) fn done(&self, user_id: UserId) {
        let mut state = self.0.lock();
        if let Some(count) = state.on_their_way.get_mut(&user_id) {
            *count -= 1;
            if *count == 0 {
                state.on_their_way.remove(&user_id);
            }
        }
    }

    /// Leaves a browser alone for a while.
    pub(super) fn pause(&self, endpoint: &str) {
        let mut state = self.0.lock();
        let failures = state.paused.get(endpoint).map_or(0, |pause| pause.failures);
        let length = FIRST_PAUSE
            .saturating_mul(1 << failures.min(10))
            .min(LONGEST_PAUSE);
        let pause = Pause {
            failures: failures + 1,
            until: Instant::now() + length,
        };
        state.paused.insert(endpoint.to_owned(), pause);
    }

    /// Forgets that a browser could not be reached.
    pub(super) fn resume(&self, endpoint: &str) {
        self.0.lock().paused.remove(endpoint);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn browser(user_id: u64, device: u64) -> Subscription {
        Subscription {
            user_id: UserId::new(user_id),
            endpoint: format!("https://push.example.com/{user_id}/{device}"),
            p256dh: String::new(),
            auth: String::new(),
        }
    }

    fn notification() -> Arc<Notification> {
        Arc::new(Notification {
            tag: "x".to_owned(),
            json: "{}".to_owned(),
            delivery: Delivery {
                lifetime: Duration::from_secs(1),
                is_urgent: false,
                replaces: false,
            },
        })
    }

    fn taken(outbox: &Outbox) -> Vec<String> {
        std::iter::from_fn(|| outbox.take())
            .map(|job| job.to.endpoint)
            .collect()
    }

    #[test]
    fn two_are_on_their_way_to_one_account_and_others_go_past_them() {
        let outbox = Outbox::default();
        let to = vec![browser(1, 1), browser(1, 2), browser(1, 3), browser(2, 1)];
        outbox.put(to, &notification());

        assert_eq!(
            taken(&outbox),
            [
                browser(1, 1).endpoint,
                browser(1, 2).endpoint,
                browser(2, 1).endpoint
            ]
        );
        outbox.done(UserId::new(1));
        assert_eq!(taken(&outbox), [browser(1, 3).endpoint]);
    }

    #[test]
    fn sixteen_are_on_their_way_and_two_thousand_wait() {
        let outbox = Outbox::default();
        let to = (0..3000).map(|user_id| browser(user_id, 1)).collect();
        outbox.put(to, &notification());

        assert_eq!(outbox.0.lock().waiting.len(), MAX_WAITING);
        assert_eq!(taken(&outbox).len(), MAX_ON_THEIR_WAY);
        outbox.done(UserId::new(0));
        assert_eq!(taken(&outbox).len(), 1);
    }

    #[test]
    fn a_browser_that_cannot_be_reached_is_left_alone_longer_and_longer() {
        let outbox = Outbox::default();
        let endpoint = browser(1, 1).endpoint;
        let pause = || {
            outbox.pause(&endpoint);
            let until = outbox.0.lock().paused[&endpoint].until;
            until.duration_since(Instant::now()).as_secs().div_ceil(60)
        };

        assert_eq!([pause(), pause(), pause()], [1, 2, 4]);
        assert_eq!((0..5).map(|_| pause()).max(), Some(60));
        outbox.put(vec![browser(1, 1)], &notification());
        assert!(outbox.take().is_none());

        outbox.resume(&endpoint);
        outbox.put(vec![browser(1, 1)], &notification());
        assert!(outbox.take().is_some());
    }
}
