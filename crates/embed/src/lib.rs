//! Shows pages of others: games, and players of other sites. The app starts it, tells it
//! what to do, and hears from it what happens, see [`veyvox_pages::engine`].
//!
//! It is Chromium, through CEF, without a window: what it paints is shown by the app. A
//! program of its own, because it is the largest and most exposed part of all: the app goes
//! on if it fails, and starts it again. It decides nothing and keeps nothing.
//!
//! Chromium starts this program again for each of its own processes, and in most of them a
//! sandbox keeps what runs there from everything else. It never runs without one.
//!
//! - `app`: how Chromium is set up, in the first process and the others.
//! - `mac`: what macOS and Chromium need before that.
//! - `renderer`: what our page and games can call, in the process that shows them.
//! - `link`: what is said to the app, and by it.
//! - `pages`: the pages that are open. `pace`: when they are painted.
//! - `guard`: what they may do. `own`: the page of ours around each.
//! - `screen`, `input`, `sound`: what somebody sees, does and hears.

mod app;
mod end;
mod guard;
mod input;
mod keys;
mod link;
#[cfg(target_os = "macos")]
mod mac;
mod own;
mod pace;
mod pages;
mod renderer;
mod screen;
mod sound;
mod text;
#[cfg(windows)]
mod windows;

/// Runs one of the processes. Returns what the system is told at its end.
#[cfg(not(windows))]
#[must_use]
pub fn start() -> i32 {
    app::run(std::ptr::null_mut())
}

/// Says that nobody starts it like this on Windows: there would be no sandbox.
#[cfg(windows)]
#[must_use]
pub fn start() -> i32 {
    // Whoever tries it looks at a console.
    eprintln!("bootstrap.exe of CEF starts this, see docs/systems/games-platform.md");
    1
}

#[cfg(windows)]
mod entry {
    use std::ffi::{c_int, c_void};

    /// What `bootstrap.exe` calls, see `cef_sandbox_win.h` of CEF.
    #[expect(unsafe_code, reason = "another program finds it by its name")]
    #[unsafe(no_mangle)]
    extern "C" fn RunWinMain(
        _instance: *mut c_void,
        _arguments: *mut u16,
        _show: c_int,
        sandbox: *mut c_void,
        _version: *mut c_void,
    ) -> c_int {
        super::app::run(sandbox.cast())
    }
}
