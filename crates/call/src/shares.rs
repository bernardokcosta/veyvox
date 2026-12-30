//! Shared screens as people count them, apart from which tracks are there right now.

use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use veyvox_domain::ids::UserId;
use veyvox_protocol::media::Source;

use crate::timers::Timers;

/// A share sent anew, for example with another codec, is away for a moment, and is still
/// the same share.
const GAP: Duration = Duration::from_secs(2);
/// Everybody comes back in their own time after the media program was away.
const GAP_AFTER_START: Duration = Duration::from_secs(10);
/// A share sent anew, or a viewer who reconnects, is nobody leaving.
const LEAVE_DELAY: Duration = Duration::from_secs(2);

/// Which others share their screen.
#[derive(Debug, Default)]
pub(crate) struct RemoteShares {
    sharing: BTreeSet<UserId>,
    gaps: Timers<UserId>,
    started_at: Option<Duration>,
}

/// What is known about the shares of others at a moment.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Seen<'a> {
    /// Whose screen is sent.
    pub(crate) sent: &'a BTreeSet<UserId>,
    /// Who is in the call.
    pub(crate) people: &'a BTreeSet<UserId>,
    /// Who says that they share nothing, which ends the wait for another track.
    pub(crate) stopped: &'a BTreeSet<UserId>,
    /// Without a connection nothing can be told about them.
    pub(crate) is_connected: bool,
}

impl RemoteShares {
    pub(crate) fn contains(&self, user_id: UserId) -> bool {
        self.sharing.contains(&user_id)
    }

    /// The connection is new: the shares of before get time to appear on it.
    pub(crate) fn started(&mut self, now: Duration) {
        self.started_at = Some(now);
    }

    pub(crate) fn next(&self) -> Option<Duration> {
        self.gaps.next()
    }

    /// The shares that are over because nothing came for too long.
    pub(crate) fn wake(&mut self, now: Duration) -> Vec<UserId> {
        let mut ended = Vec::new();
        while let Some(user_id) = self.gaps.take(now) {
            self.sharing.remove(&user_id);
            ended.push(user_id);
        }
        ended
    }

    /// The shares that are over.
    pub(crate) fn update(&mut self, seen: Seen<'_>, now: Duration) -> Vec<UserId> {
        for user_id in seen.sent {
            self.gaps.cancel(user_id);
            self.sharing.insert(*user_id);
        }
        let away: Vec<_> = self.sharing.difference(seen.sent).copied().collect();
        let mut ended = Vec::new();
        for user_id in away {
            if seen.stopped.contains(&user_id) || !seen.people.contains(&user_id) {
                self.gaps.cancel(&user_id);
                self.sharing.remove(&user_id);
                ended.push(user_id);
            } else if seen.is_connected && !self.gaps.is_set(&user_id) {
                let after_start = self.started_at.map_or(now, |at| at + GAP_AFTER_START);
                self.gaps.set(after_start.max(now + GAP), user_id);
            }
        }
        ended
    }
}

/// Who watches the share of this client.
#[derive(Debug, Default)]
pub(crate) struct ShareWatchers {
    /// Somebody may take only the sound of a share.
    watching: BTreeMap<Source, Vec<UserId>>,
    shown: BTreeSet<UserId>,
    leave_at: Option<Duration>,
}

impl ShareWatchers {
    pub(crate) const fn shown(&self) -> &BTreeSet<UserId> {
        &self.shown
    }

    pub(crate) const fn next(&self) -> Option<Duration> {
        self.leave_at
    }

    /// True if others are shown now.
    pub(crate) fn update(&mut self, source: Source, by: Vec<UserId>, now: Duration) -> bool {
        if !matches!(source, Source::Screen | Source::ScreenAudio) {
            return false;
        }
        self.watching.insert(source, by);
        let watching = self.now();
        let before = self.shown.len();
        self.shown.extend(&watching);
        self.leave_at = (watching.len() < self.shown.len()).then(|| now + LEAVE_DELAY);
        self.shown.len() != before
    }

    /// True if others are shown now.
    pub(crate) fn wake(&mut self, now: Duration) -> bool {
        if self.leave_at.is_none_or(|at| now < at) {
            return false;
        }
        self.leave_at = None;
        let watching = self.now();
        let is_change = watching != self.shown;
        self.shown = watching;
        is_change
    }

    /// The share is over. True if somebody was shown.
    pub(crate) fn clear(&mut self) -> bool {
        self.watching.clear();
        self.leave_at = None;
        !std::mem::take(&mut self.shown).is_empty()
    }

    fn now(&self) -> BTreeSet<UserId> {
        self.watching.values().flatten().copied().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANN: UserId = UserId::new(1);
    const BOB: UserId = UserId::new(2);

    const fn ms(count: u64) -> Duration {
        Duration::from_millis(count)
    }

    /// The share of Bob a minute after the call began.
    struct Scene {
        shares: RemoteShares,
        is_connected: bool,
        now: Duration,
    }

    impl Scene {
        fn new() -> Self {
            let mut scene = Self {
                shares: RemoteShares::default(),
                is_connected: true,
                now: ms(60_000),
            };
            scene.shares.started(ms(0));
            assert_eq!(scene.see(true, false, true), []);
            scene
        }

        fn see(&mut self, is_sent: bool, says_stopped: bool, is_here: bool) -> Vec<UserId> {
            let set = |is_in: bool| is_in.then_some(BOB).into_iter().collect::<BTreeSet<_>>();
            let seen = Seen {
                sent: &set(is_sent),
                people: &set(is_here),
                stopped: &set(says_stopped),
                is_connected: self.is_connected,
            };
            self.shares.update(seen, self.now)
        }

        fn wait(&mut self, count: u64) -> Vec<UserId> {
            self.now += ms(count);
            self.shares.wake(self.now)
        }
    }

    #[test]
    fn a_share_goes_on_while_it_is_sent_anew_and_is_over_when_nothing_comes() {
        let mut scene = Scene::new();
        scene.see(false, false, true);
        assert_eq!(scene.wait(1_900), []);
        scene.see(true, false, true);
        assert_eq!(scene.wait(10_000), []);

        scene.see(false, false, true);
        assert!(scene.shares.contains(BOB));
        assert_eq!(scene.wait(2_000), [BOB]);
        assert!(!scene.shares.contains(BOB));
    }

    #[test]
    fn it_is_over_at_once_when_they_say_so_or_leave() {
        let mut scene = Scene::new();
        assert_eq!(scene.see(false, true, true), [BOB]);
        scene.see(true, false, true);
        assert_eq!(scene.see(false, false, false), [BOB]);
        assert_eq!(scene.shares.next(), None);
    }

    #[test]
    fn it_waits_for_the_connection_and_longer_after_a_new_start() {
        let mut scene = Scene::new();
        scene.is_connected = false;
        scene.see(false, false, true);
        assert_eq!(scene.wait(60_000), []);

        scene.is_connected = true;
        scene.shares.started(scene.now);
        scene.see(false, false, true);
        assert_eq!(scene.wait(9_000), []);
        assert_eq!(scene.wait(1_000), [BOB]);
    }

    #[test]
    fn a_viewer_is_shown_at_once_and_goes_after_a_moment() {
        let mut watchers = ShareWatchers::default();
        assert!(watchers.update(Source::Screen, vec![ANN], ms(0)));
        assert!(watchers.update(Source::Screen, vec![ANN, BOB], ms(0)));
        assert!(!watchers.update(Source::Screen, vec![BOB], ms(0)));
        assert_eq!(watchers.shown().len(), 2);
        assert!(!watchers.wake(ms(1_999)));
        assert!(watchers.wake(ms(2_000)));
        assert_eq!(watchers.shown(), &BTreeSet::from([BOB]));
    }

    #[test]
    fn nobody_blinks_who_comes_back() {
        let mut watchers = ShareWatchers::default();
        watchers.update(Source::Screen, vec![ANN], ms(0));
        watchers.update(Source::Screen, vec![], ms(0));
        assert!(!watchers.update(Source::Screen, vec![ANN], ms(1_000)));
        assert_eq!(watchers.next(), None);
    }

    #[test]
    fn who_only_listens_counts_and_who_does_both_counts_once() {
        let mut watchers = ShareWatchers::default();
        watchers.update(Source::Screen, vec![ANN], ms(0));
        watchers.update(Source::ScreenAudio, vec![ANN, BOB], ms(0));
        assert_eq!(watchers.shown().len(), 2);
        assert!(!watchers.update(Source::Camera, vec![UserId::new(3)], ms(0)));
    }

    #[test]
    fn nobody_watches_a_share_that_is_over() {
        let mut watchers = ShareWatchers::default();
        watchers.update(Source::Screen, vec![ANN], ms(0));
        assert!(watchers.clear());
        assert!(watchers.shown().is_empty());
        assert!(!watchers.clear());
    }
}
