//! When the next picture is painted: with every one that the screen shows.
//!
//! Left alone, Chromium paints by a clock of its own. Its pictures then stand in line for two
//! or three turns of it, and come at other times than the screen wants them. So it is asked
//! for each one, and answers as soon as the page has drawn it.

use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use veyvox_pages::engine::PageCanvas;

use crate::{link::post, pages};

/// Chromium has a clock on macOS that goes with the screen.
pub(crate) const IS_KEPT: bool = cfg!(not(target_os = "macos"));
/// A screen that is shown sooner than this after the last time is none that can be waited
/// for, such as one that is switched off. In parts of the time that one picture has.
#[cfg(windows)]
const TOO_SOON: u32 = 2;

/// How often, and with which screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Beat {
    period: Duration,
    screen: Option<u64>,
}

impl Beat {
    pub(crate) fn of(canvas: PageCanvas) -> Self {
        Self {
            period: Duration::from_secs(1) / canvas.rate.max(1),
            screen: canvas.screen,
        }
    }
}

/// Asks for pictures of the pages that are shown, on a thread of its own.
pub(crate) struct Pace {
    tell: Sender<Option<Beat>>,
    beat: Option<Beat>,
}

impl Pace {
    pub(crate) fn start() -> io::Result<Self> {
        let (tell, told) = mpsc::channel();
        thread::Builder::new()
            .name("pace".to_owned())
            .spawn(move || keep(&told))?;
        Ok(Self { tell, beat: None })
    }

    /// Goes on like this from now on. `None` while nobody looks at a page.
    pub(crate) fn follow(&mut self, beat: Option<Beat>) {
        if self.beat != beat {
            self.beat = beat;
            if self.tell.send(beat).is_err() {
                tracing::error!("nobody asks for pictures any more");
            }
        }
    }
}

fn keep(told: &Receiver<Option<Beat>>) {
    // One that was asked for and is not painted yet is enough.
    let is_asked = Arc::new(AtomicBool::new(false));
    let mut clock = Clock::default();
    let mut beat = None;
    loop {
        let news = if beat.is_none() {
            match told.recv() {
                Ok(beat) => Some(beat),
                // There are no pages any more.
                Err(_) => return,
            }
        } else {
            told.try_iter().last()
        };
        beat = news.unwrap_or(beat);
        let Some(beat) = beat else {
            continue;
        };
        clock.wait(beat);
        if !is_asked.swap(true, Ordering::AcqRel) {
            let is_asked = Arc::clone(&is_asked);
            post(move || {
                is_asked.store(false, Ordering::Release);
                pages::ask_for_pictures();
            });
        }
    }
}

/// Waits for the screen, or for as long as it would need.
#[derive(Default)]
struct Clock {
    last: Option<Instant>,
    #[cfg(windows)]
    screen: crate::windows::Screen,
}

impl Clock {
    fn wait(&mut self, beat: Beat) {
        #[cfg(windows)]
        if let Some(screen) = beat.screen
            && self.screen.wait(screen)
            && self.is_late_enough(beat.period / TOO_SOON)
        {
            self.last = Some(Instant::now());
            return;
        }
        let now = Instant::now();
        let next = next(self.last, now, beat.period);
        thread::sleep(next.saturating_duration_since(now));
        self.last = Some(next);
    }

    #[cfg(windows)]
    fn is_late_enough(&self, least: Duration) -> bool {
        self.last.is_none_or(|last| last.elapsed() >= least)
    }
}

/// When a picture follows the last one. One that was missed is not made up for.
fn next(last: Option<Instant>, now: Instant, period: Duration) -> Instant {
    last.map_or(now, |last| last + period).max(now)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PERIOD: Duration = Duration::from_millis(10);

    #[test]
    fn pictures_follow_each_other_at_the_same_distance() {
        let start = Instant::now();
        let later = start + Duration::from_millis(3);

        assert_eq!(next(Some(start), later, PERIOD), start + PERIOD);
    }

    #[test]
    fn what_was_missed_is_not_made_up_for() {
        let start = Instant::now();
        let later = start + PERIOD * 5;

        assert_eq!(next(Some(start), later, PERIOD), later);
        assert_eq!(next(None, later, PERIOD), later);
    }

    #[test]
    fn a_screen_says_how_long_a_picture_has() {
        let canvas = PageCanvas {
            width: 1,
            height: 1,
            scale: 1.0,
            rate: 100,
            screen: Some(7),
            in_memory: false,
        };

        let beat = Beat {
            period: PERIOD,
            screen: Some(7),
        };
        assert_eq!(Beat::of(canvas), beat);
        // Nobody divides by nothing.
        let nothing = PageCanvas { rate: 0, ..canvas };
        assert_eq!(Beat::of(nothing).period, Duration::from_secs(1));
    }
}
