//! A thread for each device. Opening one can take seconds, and nothing else waits for it.

use std::{
    sync::Arc,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use anyhow::{Context as _, Result};
use parking_lot::{Condvar, Mutex};

/// Something that follows what is wanted of it.
pub(crate) trait Device: Send + 'static {
    /// What can be wanted.
    type Wanted: Clone + Default + Send;

    /// Becomes what is wanted. Called again whenever that changes, whenever somebody calls
    /// [`Bell::ring`], and after the time that is returned.
    fn follow(&mut self, wanted: &Self::Wanted) -> Option<Duration>;
}

struct State<W> {
    wanted: W,
    has_news: bool,
    is_over: bool,
}

struct Shared<W> {
    state: Mutex<State<W>>,
    changed: Condvar,
}

/// Lets a device look at everything again, from any thread and without waiting.
pub(crate) struct Bell<W>(Arc<Shared<W>>);

impl<W> Clone for Bell<W> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<W> Bell<W> {
    pub(crate) fn ring(&self) {
        self.0.state.lock().has_news = true;
        self.0.changed.notify_one();
    }
}

/// Runs a device until this is dropped.
pub(crate) struct Keeper<W: Default> {
    shared: Arc<Shared<W>>,
    thread: Option<JoinHandle<()>>,
}

impl<W: Clone + Default + Send + 'static> Keeper<W> {
    /// Runs what `device` makes. Nothing is wanted of it yet.
    pub(crate) fn new<D: Device<Wanted = W>>(
        name: &str,
        device: impl FnOnce(Bell<W>) -> D,
    ) -> Result<Self> {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                wanted: W::default(),
                has_news: false,
                is_over: false,
            }),
            changed: Condvar::new(),
        });
        let mut device = device(Bell(Arc::clone(&shared)));
        let of_thread = Arc::clone(&shared);
        let thread = thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || run(&of_thread, &mut device))
            .context("no thread for a device")?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    /// Wants something else from now on.
    pub(crate) fn want(&self, wanted: W) {
        let mut state = self.shared.state.lock();
        state.wanted = wanted;
        state.has_news = true;
        drop(state);
        self.shared.changed.notify_one();
    }

    pub(crate) fn bell(&self) -> Bell<W> {
        Bell(Arc::clone(&self.shared))
    }
}

impl<W: Default> Drop for Keeper<W> {
    fn drop(&mut self) {
        let mut state = self.shared.state.lock();
        state.wanted = W::default();
        state.is_over = true;
        drop(state);
        self.shared.changed.notify_one();
        if self.thread.take().is_some_and(|it| it.join().is_err()) {
            tracing::error!("the thread of a device failed");
        }
    }
}

fn run<D: Device>(shared: &Shared<D::Wanted>, device: &mut D) {
    let mut again = None::<Instant>;
    loop {
        let mut state = shared.state.lock();
        while !state.has_news && !state.is_over {
            let Some(at) = again else {
                shared.changed.wait(&mut state);
                continue;
            };
            if shared.changed.wait_until(&mut state, at).timed_out() {
                break;
            }
        }
        state.has_news = false;
        let is_over = state.is_over;
        let wanted = state.wanted.clone();
        drop(state);

        again = device.follow(&wanted).map(|wait| Instant::now() + wait);
        if is_over {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, Sender, channel};

    use super::*;

    const LONG: Duration = Duration::from_secs(10);

    struct Told(Sender<u32>, Option<Duration>);

    impl Device for Told {
        type Wanted = u32;

        fn follow(&mut self, wanted: &u32) -> Option<Duration> {
            let _ = self.0.send(*wanted);
            self.1
        }
    }

    fn keep(again: Option<Duration>) -> (Keeper<u32>, Receiver<u32>) {
        let (tell, told) = channel();
        (Keeper::new("test", |_| Told(tell, again)).unwrap(), told)
    }

    #[test]
    fn it_follows_what_is_wanted_and_lets_go_in_the_end() {
        let (keeper, told) = keep(None);
        keeper.want(3);
        assert_eq!(told.recv_timeout(LONG), Ok(3));

        drop(keeper);

        assert_eq!(told.try_recv(), Ok(0));
    }

    #[test]
    fn it_looks_again_when_the_bell_rings_or_after_a_time() {
        let (keeper, told) = keep(None);
        keeper.want(3);
        assert_eq!(told.recv_timeout(LONG), Ok(3));
        keeper.bell().ring();
        assert_eq!(told.recv_timeout(LONG), Ok(3));
        assert!(told.recv_timeout(Duration::from_millis(50)).is_err());

        let (keeper, told) = keep(Some(Duration::from_millis(5)));
        keeper.want(4);
        assert_eq!(told.recv_timeout(LONG), Ok(4));
        assert_eq!(told.recv_timeout(LONG), Ok(4));
    }
}
