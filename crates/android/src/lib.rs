//! The app for Android: a window around [`veyvox_ui`], and what that needs from the phone. Java
//! has the activity and whatever only it can ask of Android, see `java/` and `veyvox_java`.
//! See `docs/systems/clients.md`.

#[cfg(target_os = "android")]
mod adoption;
#[cfg(target_os = "android")]
mod app;
#[cfg(target_os = "android")]
mod closed;
#[cfg(target_os = "android")]
mod entry;
#[cfg(target_os = "android")]
mod files;
#[cfg(target_os = "android")]
mod keyboard;
#[cfg(any(target_os = "android", test))]
mod keys;
#[cfg(target_os = "android")]
mod labels;
#[cfg(target_os = "android")]
mod log;
#[cfg(target_os = "android")]
mod media;
#[cfg(any(target_os = "android", test))]
mod message;
#[cfg(any(target_os = "android", test))]
mod names;
#[cfg(target_os = "android")]
mod notices;
#[cfg(target_os = "android")]
mod pages;
#[cfg(target_os = "android")]
mod phone;
#[cfg(any(target_os = "android", test))]
mod push;
#[cfg(any(target_os = "android", test))]
mod reading;
#[cfg(target_os = "android")]
mod secrets;
#[cfg(target_os = "android")]
mod spoken;
#[cfg(any(target_os = "android", test))]
mod text;
#[cfg(target_os = "android")]
mod window;
