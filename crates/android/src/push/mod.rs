//! Being told by a server while the app is closed. Android ends or freezes what nobody looks
//! at, and lets only few apps be woken: here it is one that the person chose for all of theirs,
//! by the rules of [UnifiedPush](https://unifiedpush.org/developers/spec/android/). It hands
//! over bytes that only this app can read. See `docs/systems/push.md`.

#[cfg(target_os = "android")]
mod subscriber;

pub(crate) mod sealed;
pub(crate) mod told;

#[cfg(target_os = "android")]
pub(crate) use subscriber::{Subscriber, receive};
