use dioxus::prelude::*;
use tokio::sync::watch;

/// What the host says about something that goes on without the app.
pub(crate) fn use_watched<T: Clone + PartialEq + 'static>(
    receiver: impl FnOnce() -> watch::Receiver<T>,
) -> Signal<T> {
    let receiver = use_hook(|| CopyValue::new(receiver()));
    let mut now = use_signal(|| receiver.read().borrow().clone());
    use_future(move || {
        let mut receiver = receiver.read().clone();
        async move {
            loop {
                let next = receiver.borrow_and_update().clone();
                if *now.peek() != next {
                    now.set(next);
                }
                if receiver.changed().await.is_err() {
                    // Whoever said it is gone, and with it the app.
                    break;
                }
            }
        }
    });
    now
}
