//! How large the pictures of others are asked for: as large as they are drawn. A tile in a
//! corner must not cost the connection what a full screen does.

use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use veyvox_domain::ids::UserId;
use veyvox_protocol::media::Source;

use crate::timers::Timers;

/// The smallest size there is, whatever that is: keeps a picture going that is not on the
/// screen now.
const SMALLEST: u32 = 1;
/// What is asked for at first, before anything draws it: the picture only gets its place on
/// the screen when it arrives. Growing from the smallest would start every one blurred.
const FIRST_CAMERA: u32 = 640;
const FIRST_SCREEN: u32 = 1_920;
/// Requests are made in these steps, so that somebody dragging the edge of a window does
/// not ask for a new size with every pixel.
const STEPS: [u32; 9] = [160, 320, 480, 640, 960, 1_280, 1_920, 2_560, 3_840];
/// How much larger a picture may be drawn before the next size is worth its cost.
const STRETCH: f64 = 1.15;
/// Text on a shared screen has to stay sharp: it is asked for as if it was drawn larger.
const SCREEN_DETAIL: f64 = 2.0;
/// Less is asked for only after this long: a layout that changes back must not blur.
const SHRINK_DELAY: Duration = Duration::from_secs(2);
/// A window behind others for a moment is not worth a new key frame either.
const HIDDEN_DELAY: Duration = Duration::from_secs(5);

/// How many pictures of others are received.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Receive {
    /// Every camera, except those that were closed.
    #[default]
    Normal,
    /// The same cameras as small as possible. A shared screen keeps its quality: small text
    /// in it would not be readable.
    Saver,
    /// No pictures. Voices and the sound of watched shares stay.
    Audio,
}

/// Something of somebody.
type Key = (UserId, Source);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Timer {
    Shrink(Key),
    Hidden,
}

/// Decides what is asked for.
#[derive(Debug, Default)]
pub(crate) struct WatchList {
    receive: Receive,
    /// Whose shares are watched.
    shares: BTreeSet<UserId>,
    /// Whose cameras are not.
    closed: BTreeSet<UserId>,
    drawn: BTreeMap<Key, u32>,
    is_hidden: bool,
    sent: BTreeSet<Key>,
    asked: BTreeMap<Key, u32>,
    timers: Timers<Timer>,
    /// What is to be asked for now.
    changes: Vec<(UserId, Source, Option<u32>)>,
}

impl WatchList {
    /// What is to be asked for since the last time.
    pub(crate) fn take_changes(&mut self) -> Vec<(UserId, Source, Option<u32>)> {
        std::mem::take(&mut self.changes)
    }

    pub(crate) fn watches(&self, user_id: UserId) -> bool {
        self.shares.contains(&user_id)
    }

    pub(crate) fn is_closed(&self, user_id: UserId) -> bool {
        self.closed.contains(&user_id)
    }

    pub(crate) fn next(&self) -> Option<Duration> {
        self.timers.next()
    }

    pub(crate) fn wake(&mut self, now: Duration) {
        while let Some(timer) = self.timers.take(now) {
            match timer {
                Timer::Hidden => {
                    self.is_hidden = true;
                    self.update(now);
                }
                Timer::Shrink(key) => {
                    if self.sent.contains(&key) {
                        self.set(key, self.wanted(key));
                    }
                }
            }
        }
    }

    /// What others send.
    pub(crate) fn set_sent(&mut self, sent: BTreeSet<Key>, now: Duration) {
        if self.sent != sent {
            self.sent = sent;
            self.update(now);
        }
    }

    pub(crate) fn set_receive(&mut self, receive: Receive, now: Duration) {
        if self.receive != receive {
            self.receive = receive;
            self.update(now);
        }
    }

    pub(crate) fn watch_share(&mut self, user_id: UserId, is_watched: bool, now: Duration) {
        let is_new = if is_watched {
            self.shares.insert(user_id)
        } else {
            self.shares.remove(&user_id)
        };
        if is_new {
            self.update(now);
        }
    }

    pub(crate) fn close_camera(&mut self, user_id: UserId, is_closed: bool, now: Duration) {
        let is_new = if is_closed {
            self.closed.insert(user_id)
        } else {
            self.closed.remove(&user_id)
        };
        if is_new {
            self.update(now);
        }
    }

    /// How large pictures are drawn now, in device pixels on their longer side, where each
    /// is largest.
    pub(crate) fn set_drawn(&mut self, drawn: BTreeMap<Key, u32>, now: Duration) {
        if self.drawn != drawn {
            self.drawn = drawn;
            self.update(now);
        }
    }

    pub(crate) fn set_visible(&mut self, is_visible: bool, now: Duration) {
        if !is_visible {
            if !self.is_hidden && !self.timers.is_set(&Timer::Hidden) {
                self.timers.set(now + HIDDEN_DELAY, Timer::Hidden);
            }
            return;
        }
        self.timers.cancel(&Timer::Hidden);
        if self.is_hidden {
            self.is_hidden = false;
            self.update(now);
        }
    }

    fn update(&mut self, now: Duration) {
        let gone = self.asked.keys().filter(|key| !self.sent.contains(key));
        let gone: Vec<_> = gone.copied().collect();
        for key in gone {
            // Forgotten, so that the next one starts as large as a new one.
            self.timers.cancel(&Timer::Shrink(key));
            self.set(key, None);
        }
        for key in self.sent.clone() {
            self.ask(key, now);
        }
    }

    fn ask(&mut self, key: Key, now: Duration) {
        let wanted = self.wanted(key);
        let asked = self.asked.get(&key).copied();
        if let (Some(wanted), Some(asked)) = (wanted, asked)
            && wanted < asked
        {
            if !self.timers.is_set(&Timer::Shrink(key)) {
                self.timers.set(now + SHRINK_DELAY, Timer::Shrink(key));
            }
            return;
        }
        self.timers.cancel(&Timer::Shrink(key));
        self.set(key, wanted);
        if wanted.is_some() && asked.is_none() {
            // Less than the first size soon, if nothing drew it by then.
            self.ask(key, now);
        }
    }

    fn set(&mut self, key: Key, size: Option<u32>) {
        let before = match size {
            Some(size) => self.asked.insert(key, size),
            None => self.asked.remove(&key),
        };
        if before != size {
            self.changes.push((key.0, key.1, size));
        }
    }

    fn wanted(&self, key: Key) -> Option<u32> {
        let (user_id, source) = key;
        match source {
            // Every voice is received without asking.
            Source::Microphone => None,
            Source::Camera => match self.receive {
                Receive::Audio => None,
                _ if self.closed.contains(&user_id) => None,
                Receive::Saver => Some(SMALLEST),
                Receive::Normal => Some(self.size_on_screen(key, FIRST_CAMERA, 1.0)),
            },
            _ if !self.shares.contains(&user_id) => None,
            Source::ScreenAudio => Some(SMALLEST),
            Source::Screen => (self.receive != Receive::Audio)
                .then(|| self.size_on_screen(key, FIRST_SCREEN, SCREEN_DETAIL)),
        }
    }

    fn size_on_screen(&self, key: Key, first: u32, detail: f64) -> u32 {
        if self.is_hidden {
            return SMALLEST;
        }
        match self.drawn.get(&key) {
            Some(drawn) => step(*drawn, detail),
            None if self.asked.contains_key(&key) => SMALLEST,
            None => first,
        }
    }
}

fn step(drawn: u32, detail: f64) -> u32 {
    if drawn == 0 {
        return SMALLEST;
    }
    let needed = f64::from(drawn) * detail / STRETCH;
    let largest = STEPS[STEPS.len() - 1];
    STEPS
        .into_iter()
        .find(|step| f64::from(*step) >= needed)
        .unwrap_or(largest)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const BOB: UserId = UserId::new(2);
    const CAMERA: Key = (BOB, Source::Camera);
    const SCREEN: Key = (BOB, Source::Screen);
    const SOUND: Key = (BOB, Source::ScreenAudio);

    /// A list and what was asked for because of it.
    struct Scene {
        list: WatchList,
        asked: BTreeMap<Key, u32>,
        now: Duration,
    }

    impl Scene {
        fn with(sent: &[Key]) -> Self {
            let mut scene = Self {
                list: WatchList::default(),
                asked: BTreeMap::new(),
                now: Duration::ZERO,
            };
            scene.send(sent);
            scene
        }

        fn act(&mut self, act: impl FnOnce(&mut WatchList, Duration)) {
            act(&mut self.list, self.now);
            self.settle();
        }

        fn settle(&mut self) {
            for (user_id, source, size) in self.list.take_changes() {
                match size {
                    Some(size) => self.asked.insert((user_id, source), size),
                    None => self.asked.remove(&(user_id, source)),
                };
            }
        }

        fn send(&mut self, sent: &[Key]) {
            let sent = sent.iter().copied().collect();
            self.act(|list, now| list.set_sent(sent, now));
        }

        fn draw(&mut self, size: Option<u32>) {
            let drawn = size.map(|size| (CAMERA, size)).into_iter().collect();
            self.act(|list, now| list.set_drawn(drawn, now));
        }

        fn wait(&mut self, ms: u64) {
            let end = self.now + Duration::from_millis(ms);
            while let Some(at) = self.list.next().filter(|at| *at <= end) {
                self.now = at;
                self.list.wake(at);
                self.settle();
            }
            self.now = end;
        }

        fn size(&self, key: Key) -> Option<u32> {
            self.asked.get(&key).copied()
        }
    }

    #[rstest]
    #[case::nowhere(0, 1.0, 1)]
    #[case::small(100, 1.0, 160)]
    #[case::a_bit_stretched(360, 1.0, 320)]
    #[case::too_much_to_stretch(400, 1.0, 480)]
    #[case::exact(1_920, 1.0, 1_920)]
    #[case::larger_than_any(9_000, 1.0, 3_840)]
    #[case::a_screen(640, 2.0, 1_280)]
    #[case::a_large_screen(1_000, 2.0, 1_920)]
    fn a_size_is_one_of_a_few(#[case] drawn: u32, #[case] detail: f64, #[case] size: u32) {
        assert_eq!(step(drawn, detail), size);
    }

    #[test]
    fn a_camera_starts_sharp_enough_before_it_has_a_place() {
        assert_eq!(Scene::with(&[CAMERA]).size(CAMERA), Some(640));
    }

    #[test]
    fn it_grows_at_once_and_shrinks_only_when_it_stays_small() {
        let mut scene = Scene::with(&[CAMERA]);
        scene.draw(Some(1_280));
        assert_eq!(scene.size(CAMERA), Some(1_280));

        scene.draw(Some(300));
        scene.wait(1_900);
        assert_eq!(scene.size(CAMERA), Some(1_280));
        scene.wait(200);
        assert_eq!(scene.size(CAMERA), Some(320));
    }

    #[test]
    fn it_keeps_its_size_when_the_layout_goes_back_in_time() {
        let mut scene = Scene::with(&[CAMERA]);
        scene.draw(Some(1_280));
        scene.draw(None);
        scene.wait(1_000);
        scene.draw(Some(1_280));
        scene.wait(5_000);

        assert_eq!(scene.size(CAMERA), Some(1_280));
    }

    #[test]
    fn a_closed_camera_is_not_received_nor_any_in_audio_only() {
        let mut scene = Scene::with(&[CAMERA]);
        scene.act(|list, now| list.close_camera(BOB, true, now));
        assert_eq!(scene.size(CAMERA), None);
        scene.act(|list, now| list.close_camera(BOB, false, now));
        assert!(scene.size(CAMERA).is_some());
        scene.act(|list, now| list.set_receive(Receive::Audio, now));
        assert_eq!(scene.size(CAMERA), None);
    }

    #[test]
    fn the_data_saver_asks_for_the_smallest() {
        let mut scene = Scene::with(&[CAMERA]);
        scene.draw(Some(1_280));
        scene.act(|list, now| list.set_receive(Receive::Saver, now));
        scene.wait(2_000);

        assert_eq!(scene.size(CAMERA), Some(1));
    }

    #[test]
    fn a_camera_that_was_off_starts_like_a_new_one() {
        let mut scene = Scene::with(&[CAMERA]);
        scene.draw(Some(200));
        scene.wait(2_000);
        scene.draw(None);
        scene.send(&[]);
        scene.send(&[CAMERA]);

        assert_eq!(scene.size(CAMERA), Some(640));
    }

    #[test]
    fn a_share_comes_with_its_sound_only_when_it_is_watched() {
        let mut scene = Scene::with(&[SCREEN, SOUND]);
        assert_eq!((scene.size(SCREEN), scene.size(SOUND)), (None, None));
        scene.act(|list, now| list.watch_share(BOB, true, now));
        assert_eq!(scene.size(SCREEN), Some(1_920));
        assert_eq!(scene.size(SOUND), Some(1));
        scene.act(|list, now| list.set_receive(Receive::Audio, now));
        assert_eq!((scene.size(SCREEN), scene.size(SOUND)), (None, Some(1)));
    }

    #[test]
    fn a_hidden_window_receives_little_after_a_while_and_everything_again_at_once() {
        let mut scene = Scene::with(&[CAMERA]);
        scene.draw(Some(1_280));
        scene.act(|list, now| list.set_visible(false, now));
        scene.wait(4_000);
        scene.act(|list, now| list.set_visible(true, now));
        scene.wait(10_000);
        assert_eq!(scene.size(CAMERA), Some(1_280));

        scene.act(|list, now| list.set_visible(false, now));
        scene.wait(7_100);
        assert_eq!(scene.size(CAMERA), Some(1));
        scene.act(|list, now| list.set_visible(true, now));
        assert_eq!(scene.size(CAMERA), Some(1_280));
    }
}
