//! The loop that all captures of a screen have in common, whatever gives the pictures.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use crate::{
    Picture, Plan, Problem,
    capture::Cadence,
    screen::See,
    worker::{Wake, Work},
};

/// How long to wait for the first picture.
const PATIENCE: Duration = Duration::from_secs(10);
/// How often to look whether what is captured is still there. Some of it goes without anybody
/// telling.
const LOOK: Duration = Duration::from_millis(500);

/// Something whose picture changes now and then.
pub(crate) trait Live {
    /// Whether it has to be asked for changes. If not, it tells the [`Work`] of them.
    const IS_ASKED: bool;

    /// The picture as it is now, in the size of the plan. `None` if it is the same as before.
    ///
    /// # Errors
    ///
    /// If there will be no more.
    fn take(&mut self, plan: Plan) -> Result<Option<Arc<dyn Picture>>, Problem>;

    /// Whether it went without telling.
    fn is_gone(&mut self) -> bool {
        false
    }
}

/// Passes pictures on until it is told to stop or what is captured is gone.
///
/// # Errors
///
/// Why there are no more pictures.
pub(crate) fn run<L: Live>(
    live: &mut L,
    plan: Plan,
    work: &Work,
    opened: &mut dyn FnMut(),
    mut see: See,
) -> Result<(), Problem> {
    let start = Instant::now();
    let (mut plan, mut cadence) = (plan, Cadence::new(plan));
    let mut last: Option<Arc<dyn Picture>> = None;
    // Since when, or from when on, there may be a new picture.
    let mut ready = Some(start);
    let mut looked = start;
    loop {
        // One that comes too early is not lost: it may be the last for a long time.
        let next = ready.map(|ready| cadence.due().map_or(ready, |due| due.max(ready)));
        let until = [next, cadence.again()].into_iter().flatten();
        match work.wait(until.fold(looked + LOOK, Instant::min)) {
            Wake::Stop => return Ok(()),
            Wake::Closed => return Err(Problem::Missing),
            Wake::Picture => ready = Some(Instant::now()),
            Wake::Plan(other) => {
                plan = other;
                cadence.set(plan);
                // Whoever gives the pictures may have to know it before there is another one.
                ready.get_or_insert_with(Instant::now);
            }
            Wake::Time => {}
        }

        let now = Instant::now();
        if ready.is_some_and(|ready| now >= ready) && cadence.is_due(now) {
            let picture = live.take(plan)?;
            let pause = if picture.is_some() {
                Duration::ZERO
            } else {
                plan.pause()
            };
            ready = L::IS_ASKED.then(|| now + pause);
            if let Some(picture) = picture {
                last = Some(Arc::clone(&picture));
                cadence.changed(now);
                see(picture, now);
            }
        }
        if cadence.again().is_some_and(|again| again <= now)
            && let Some(last) = &last
        {
            cadence.repeated(now);
            see(Arc::clone(last), now);
        }

        if last.is_some() {
            opened();
        } else if start.elapsed() > PATIENCE {
            tracing::warn!("a screen gives no picture");
            return Err(Problem::Failed);
        }
        if now >= looked + LOOK {
            looked = now;
            if live.is_gone() {
                return Err(Problem::Missing);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, channel};

    use super::*;
    use crate::{MemoryPicture, Size, worker::Worker};

    const LONG: Duration = Duration::from_secs(5);
    const PLAN: Plan = Plan {
        most: Some(Size::new(4, 4)),
        rate: 50,
    };

    /// Gives pictures until there are none, which are of the size of the plan.
    struct Film<const IS_ASKED: bool> {
        left: u32,
        goes: bool,
    }

    impl<const IS_ASKED: bool> Live for Film<IS_ASKED> {
        const IS_ASKED: bool = IS_ASKED;

        fn take(&mut self, plan: Plan) -> Result<Option<Arc<dyn Picture>>, Problem> {
            let Some(left) = self.left.checked_sub(1) else {
                return Ok(None);
            };
            self.left = left;
            let picture = MemoryPicture::new(plan.size_of(Size::new(64, 64)));
            Ok(Some(Arc::new(picture)))
        }

        fn is_gone(&mut self) -> bool {
            self.goes && self.left == 0
        }
    }

    type Pictures = Receiver<Arc<dyn Picture>>;

    fn open<const IS_ASKED: bool>(
        mut film: Film<IS_ASKED>,
        begin: impl FnOnce(&Arc<Work>) + Send + 'static,
    ) -> (Worker, Pictures, Receiver<Problem>) {
        let (tell, pictures) = channel();
        let (end, ended) = channel();
        let worker = Worker::open(
            "test",
            PLAN,
            // Whoever looks at only one of them does not keep the other.
            move |problem| {
                let _ = end.send(problem);
            },
            move |work, opened| {
                begin(work);
                let see: See = Box::new(move |picture, _| drop(tell.send(picture)));
                run(&mut film, PLAN, work, opened, see)
            },
        )
        .unwrap();
        (worker, pictures, ended)
    }

    /// How many different pictures there were.
    fn different(pictures: &Pictures) -> usize {
        let mut all: Vec<_> = pictures.try_iter().collect();
        all.dedup_by(|one, other| Arc::ptr_eq(one, other));
        all.len()
    }

    #[test]
    fn what_is_asked_gives_all_its_pictures_and_then_the_last_one_again() {
        let film = Film::<true> {
            left: 5,
            goes: false,
        };
        let (_worker, pictures, _) = open(film, |_| {});
        std::thread::sleep(Duration::from_millis(400));

        let all: Vec<_> = pictures.try_iter().collect();
        assert!(all.len() > 7, "only {}", all.len());
        assert!(Arc::ptr_eq(&all[4], &all[all.len() - 1]));
        assert!(!Arc::ptr_eq(&all[3], &all[4]));
    }

    #[test]
    fn a_picture_that_comes_too_early_is_passed_on_later() {
        let film = Film::<false> {
            left: 9,
            goes: false,
        };
        let (_worker, pictures, _) = open(film, |work| {
            let work = Arc::clone(work);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(100));
                work.has_picture();
                std::thread::sleep(Duration::from_millis(5));
                work.has_picture();
            });
        });
        std::thread::sleep(Duration::from_millis(300));

        assert_eq!(different(&pictures), 3);
    }

    #[test]
    fn another_plan_makes_the_next_picture_smaller() {
        let film = Film::<true> {
            left: u32::MAX,
            goes: false,
        };
        let (worker, pictures, _) = open(film, |_| {});
        assert_eq!(pictures.recv_timeout(LONG).unwrap().size(), Size::new(4, 4));
        worker.set(Plan {
            most: Some(Size::new(2, 2)),
            ..PLAN
        });

        let mut later = pictures.iter().take(50);
        assert!(later.any(|picture| picture.size() == Size::new(2, 2)));
    }

    #[test]
    fn what_goes_without_telling_is_missing() {
        let film = Film::<true> {
            left: 1,
            goes: true,
        };
        let (_worker, _pictures, ended) = open(film, |_| {});

        assert_eq!(ended.recv_timeout(LONG), Ok(Problem::Missing));
    }
}
