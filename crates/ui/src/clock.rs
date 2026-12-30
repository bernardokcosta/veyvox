//! What time it is, for what changes with it.

use std::time::Duration;

use dioxus::prelude::*;
use veyvox_client::time::sleep;

use crate::{
    host::{now_ms, use_host},
    texts::{Texts, use_texts},
    watched::use_watched,
};

const SECOND: Duration = Duration::from_secs(1);
/// How late "today" may become "yesterday".
const MINUTE: Duration = Duration::from_secs(60);

/// A time of today. It changes only when the day does.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Today(Signal<i64>);

/// Whether somebody can see the app. Nothing has to be right by the second while nobody does.
#[derive(Clone, Copy, PartialEq)]
struct Watched(Memo<bool>);

/// Follows the days, and whether somebody looks, for everything below.
pub(crate) fn use_clock(texts: Texts) {
    let host = use_host();
    let window = use_watched(|| host.window());
    let is_visible = use_memo(move || window.read().is_visible);
    use_context_provider(|| Watched(is_visible));

    let mut today = use_context_provider(|| Today(Signal::new(now_ms())));
    use_future(move || async move {
        loop {
            sleep(MINUTE).await;
            let now = now_ms();
            if !texts.is_same_day(*today.0.peek(), now) {
                today.0.set(now);
            }
        }
    });
}

/// When a message was sent, in words that stay true the next day.
pub(crate) fn use_when(at_ms: i64) -> String {
    let today: Today = use_context();
    use_texts().when(at_ms, (today.0)())
}

/// The time now in milliseconds since 1970, every second anew while `is_running` and
/// somebody can see it.
pub(crate) fn use_seconds(is_running: bool) -> i64 {
    let mut now = use_signal(now_ms);
    let mut is_running_now = use_signal(|| is_running);
    if *is_running_now.peek() != is_running {
        is_running_now.set(is_running);
    }
    let watched = use_hook(try_consume_context::<Watched>);
    let is_watched = move || watched.is_none_or(|it| (it.0)());
    use_resource(move || async move {
        while is_running_now() && is_watched() {
            now.set(now_ms());
            sleep(SECOND).await;
        }
    });
    if is_running { now() } else { *now.peek() }
}
