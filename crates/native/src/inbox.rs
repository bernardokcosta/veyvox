//! What happens outside of the window and the app has to answer.

use std::sync::Arc;

use tokio::sync::{Mutex, mpsc};
use veyvox_ui::Call;

/// More than this do not wait for an answer. The app answers at once, so this many only come
/// while it cannot, and then the newest is one too many.
const WAITING: usize = 8;

/// From whatever thread something happens on, to the app.
#[derive(Clone)]
pub struct Calls {
    waiting: mpsc::Sender<Call>,
    heard: Arc<Mutex<mpsc::Receiver<Call>>>,
}

impl Default for Calls {
    /// Nothing happened yet.
    fn default() -> Self {
        let (waiting, heard) = mpsc::channel(WAITING);
        Self {
            waiting,
            heard: Arc::new(Mutex::new(heard)),
        }
    }
}

impl Calls {
    /// Tells the app that something happened.
    pub fn tell(&self, call: Call) {
        if self.waiting.try_send(call).is_err() {
            tracing::warn!("something happened, and nobody answers");
        }
    }

    /// The next thing that happens.
    pub fn next(&self) -> impl Future<Output = Call> + use<> {
        let heard = Arc::clone(&self.heard);
        async move {
            let next = heard.lock().await.recv().await;
            match next {
                Some(call) => call,
                // The app ends.
                None => std::future::pending().await,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn what_happened_while_nobody_asked_is_answered_later() {
        let calls = Calls::default();
        calls.tell(Call::Looks);
        calls.tell(Call::ChooseServer);

        assert_eq!(calls.next().await, Call::Looks);
        assert_eq!(calls.next().await, Call::ChooseServer);
    }

    #[tokio::test]
    async fn an_answer_that_nobody_waits_for_any_more_loses_nothing() {
        let calls = Calls::default();
        drop(calls.next());
        calls.tell(Call::Looks);

        assert_eq!(calls.next().await, Call::Looks);
    }
}
