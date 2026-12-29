//! Keys on their way to a call.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use tokio::sync::{Mutex, mpsc};
use veyvox_ui::KeyPress;

/// More than anybody presses while a call looks elsewhere for a moment.
const WAITING: usize = 32;
/// What is older was pressed while there was no call.
const FRESH: Duration = Duration::from_secs(1);

/// From the thread that hears the keys to whoever asks.
#[derive(Clone)]
pub(super) struct Presses {
    waiting: mpsc::Sender<(Instant, KeyPress)>,
    heard: Arc<Mutex<mpsc::Receiver<(Instant, KeyPress)>>>,
}

impl Presses {
    pub(super) fn new() -> Self {
        let (waiting, heard) = mpsc::channel(WAITING);
        Self {
            waiting,
            heard: Arc::new(Mutex::new(heard)),
        }
    }

    /// Never waits.
    pub(super) fn tell(&self, press: KeyPress) {
        self.tell_at(Instant::now(), press);
    }

    fn tell_at(&self, time: Instant, press: KeyPress) {
        // With a full queue nobody asked for long, and the first one who does throws all of
        // it away.
        let _ = self.waiting.try_send((time, press));
    }

    /// The next one from now on.
    pub(super) fn next(&self) -> impl Future<Output = KeyPress> + use<> {
        let heard = Arc::clone(&self.heard);
        async move {
            let mut heard = heard.lock().await;
            loop {
                match heard.recv().await {
                    Some((time, press)) if time.elapsed() < FRESH => return press,
                    Some(_) => {}
                    // The app ends.
                    None => return std::future::pending().await,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use veyvox_ui::KeyAction;

    use super::*;

    const fn press(is_down: bool) -> KeyPress {
        KeyPress {
            action: KeyAction::PushToTalk,
            is_down,
        }
    }

    #[tokio::test]
    async fn what_was_pressed_without_a_call_is_forgotten() {
        let presses = Presses::new();
        let Some(before) = Instant::now().checked_sub(FRESH * 2) else {
            return;
        };
        for _ in 0..WAITING * 2 {
            presses.tell_at(before, press(true));
        }
        let next = tokio::spawn(presses.next());
        tokio::task::yield_now().await;

        presses.tell(press(false));

        assert_eq!(next.await.unwrap(), press(false));
    }

    #[tokio::test]
    async fn a_key_that_goes_up_between_two_questions_is_not_missed() {
        let presses = Presses::new();
        presses.tell(press(true));
        presses.tell(press(false));

        assert_eq!(presses.next().await, press(true));
        assert_eq!(presses.next().await, press(false));
    }
}
