//! The thread of an open device, and how it goes on when devices come and go.

use std::{
    fmt,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use parking_lot::{Condvar, Mutex};

use crate::Problem;

/// How long to wait before a lost device is opened again. One that is unplugged is gone for
/// good, but a headset that changes its profile, or a device with another rate, is back at
/// once, and another default can take a moment.
const PAUSES: [Duration; 4] = [
    Duration::from_millis(50),
    Duration::from_millis(150),
    Duration::from_millis(300),
    Duration::from_millis(500),
];

/// Whoever worked this long was not opened in vain.
const STEADY: Duration = Duration::from_secs(5);

/// Why a stream is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ending {
    /// It was told to stop.
    Stopped,
    /// The system has another default, or the device another format.
    Changed,
    /// It does not work, or not any more.
    Lost(Problem),
}

/// Something that can be opened, again and again.
pub(crate) trait Stream: Send {
    /// Opens the device and works until something ends it. Says so once it is open.
    fn run(&mut self, stop: &Stop, opened: &mut dyn FnMut()) -> Ending;
}

/// How a thread learns that it shall stop.
#[derive(Default)]
pub(crate) struct Stop {
    is_wanted: AtomicBool,
    wake: Mutex<Option<Box<dyn Fn() + Send>>>,
    asked: Condvar,
}

impl fmt::Debug for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Stop").field(&self.is_wanted).finish()
    }
}

/// As long as it exists, the thread is woken with what it was made with.
pub(crate) struct Waking<'a>(&'a Stop);

impl Drop for Waking<'_> {
    fn drop(&mut self) {
        *self.0.wake.lock() = None;
    }
}

impl Stop {
    pub(crate) fn is_wanted(&self) -> bool {
        self.is_wanted.load(Ordering::Acquire)
    }

    /// Says how to end the waiting of the thread, which is not for this. It is never called
    /// after what is returned is gone.
    pub(crate) fn waking(&self, wake: impl Fn() + Send + 'static) -> Waking<'_> {
        let mut place = self.wake.lock();
        if self.is_wanted() {
            wake();
        }
        *place = Some(Box::new(wake));
        Waking(self)
    }

    /// Waits, but not longer than until it shall stop.
    pub(crate) fn pause(&self, time: Duration) {
        let until = Instant::now() + time;
        let mut guard = self.wake.lock();
        while !self.is_wanted() {
            if self.asked.wait_until(&mut guard, until).timed_out() {
                return;
            }
        }
    }

    fn ask(&self) {
        let wake = self.wake.lock();
        self.is_wanted.store(true, Ordering::Release);
        if let Some(wake) = &*wake {
            wake();
        }
        self.asked.notify_all();
    }
}

/// A running thread. It is over when this is dropped.
#[derive(Debug)]
pub(crate) struct Worker {
    stop: Arc<Stop>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    /// Opens something on a thread of its own and waits until it is open. If it ends without
    /// being asked to, `ended` learns why.
    ///
    /// # Errors
    ///
    /// If it cannot be opened. `ended` is not called then.
    pub(crate) fn open(
        name: &str,
        mut stream: impl Stream + 'static,
        ended: impl FnOnce(Problem) + Send + 'static,
    ) -> Result<Self, Problem> {
        let (tell, told) = mpsc::sync_channel(1);
        let worker = Self::spawn(name, move |stop| {
            follow(&mut stream, stop, &tell, &PAUSES, ended);
        })?;
        told.recv().unwrap_or(Err(Problem::Failed))?;
        Ok(worker)
    }

    pub(crate) fn spawn(
        name: &str,
        work: impl FnOnce(&Stop) + Send + 'static,
    ) -> Result<Self, Problem> {
        let stop = Arc::new(Stop::default());
        let of_thread = Arc::clone(&stop);
        let thread = thread::Builder::new()
            .name(name.into())
            .spawn(move || work(&of_thread))
            .map_err(|error| {
                tracing::error!(%error, "no thread for a device");
                Problem::Failed
            })?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.ask();
        let Some(thread) = self.thread.take() else {
            return;
        };
        // Whoever drops it from its own thread cannot wait for it, but it ends by itself.
        if thread.thread().id() != thread::current().id() && thread.join().is_err() {
            tracing::error!("the thread of a device failed");
        }
    }
}

/// Keeps a stream open: opens it again when the system has another default, and a few times
/// when it is lost.
fn follow(
    stream: &mut dyn Stream,
    stop: &Stop,
    first: &mpsc::SyncSender<Result<(), Problem>>,
    pauses: &[Duration],
    ended: impl FnOnce(Problem),
) {
    let mut is_first = true;
    let mut lost = 0;
    loop {
        let begun = Instant::now();
        let ending = stream.run(stop, &mut || {
            if std::mem::take(&mut is_first) {
                // Nobody waits for it twice.
                let _ = first.send(Ok(()));
            }
        });
        if stop.is_wanted() || ending == Ending::Stopped {
            return;
        }
        if is_first {
            let problem = match ending {
                Ending::Lost(problem) => problem,
                Ending::Changed | Ending::Stopped => Problem::Failed,
            };
            let _ = first.send(Err(problem));
            return;
        }

        if begun.elapsed() > STEADY {
            lost = 0;
        }
        match (ending, pauses.get(lost)) {
            (Ending::Lost(problem), None) => {
                tracing::info!(%problem, "a device is lost");
                ended(problem);
                return;
            }
            // Another default is opened at once, unless that goes on and on.
            (Ending::Changed | Ending::Stopped, _) if lost == 0 => {}
            (_, pause) => stop.pause(pause.or(pauses.last()).copied().unwrap_or_default()),
        }
        lost += 1;
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::VecDeque,
        sync::mpsc::{Receiver, channel},
    };

    use rstest::rstest;

    use super::*;

    /// Opens or fails as it was told before, then stays open until it is stopped.
    struct Script {
        steps: VecDeque<(bool, Ending)>,
        opened: mpsc::Sender<()>,
    }

    impl Stream for Script {
        fn run(&mut self, stop: &Stop, opened: &mut dyn FnMut()) -> Ending {
            let now = self.steps.pop_front();
            if now.is_none_or(|(opens, _)| opens) {
                opened();
                self.opened.send(()).unwrap();
            }
            if let Some((_, ending)) = now {
                return ending;
            }

            let (wake, woken) = channel();
            let _waking = stop.waking(move || wake.send(()).unwrap());
            woken.recv().unwrap();
            Ending::Stopped
        }
    }

    type Opened = (Result<Worker, Problem>, Receiver<()>, Receiver<Problem>);

    fn open(steps: &[(bool, Ending)]) -> Opened {
        let (opened, openings) = channel();
        let (tell, problems) = channel();
        let script = Script {
            steps: steps.iter().copied().collect(),
            opened,
        };
        let worker = Worker::open("test", script, move |problem| tell.send(problem).unwrap());
        (worker, openings, problems)
    }

    const GONE: (bool, Ending) = (false, Ending::Lost(Problem::Missing));

    #[test]
    fn what_cannot_be_opened_is_told_and_not_tried_again() {
        let (worker, openings, problems) = open(&[(false, Ending::Lost(Problem::Denied))]);

        assert_eq!(worker.err(), Some(Problem::Denied));
        assert!(openings.recv().is_err());
        assert!(problems.recv().is_err());
    }

    #[rstest]
    #[case::another_default(&[(true, Ending::Changed)], 2)]
    #[case::lost_for_a_moment(&[(true, Ending::Lost(Problem::Failed)), GONE, GONE], 2)]
    fn it_is_opened_again_and_nobody_notices(
        #[case] steps: &[(bool, Ending)],
        #[case] times: usize,
    ) {
        let (worker, openings, problems) = open(steps);
        assert!(worker.is_ok());
        for _ in 0..times {
            openings.recv_timeout(Duration::from_secs(5)).unwrap();
        }

        drop(worker);
        assert!(problems.recv().is_err());
    }

    #[test]
    fn what_stays_lost_ends_with_its_problem() {
        let (worker, _openings, problems) = open(&[(true, GONE.1), GONE, GONE, GONE, GONE]);
        assert!(worker.is_ok());

        assert_eq!(
            problems.recv_timeout(Duration::from_secs(5)),
            Ok(Problem::Missing)
        );
    }

    #[test]
    fn dropping_it_waits_for_no_pause() {
        let (worker, openings, problems) = open(&[(true, GONE.1), GONE, GONE, GONE]);
        openings.recv().unwrap();
        let begun = Instant::now();
        drop(worker);

        assert!(begun.elapsed() < Duration::from_millis(900));
        assert!(problems.recv().is_err());
    }
}
