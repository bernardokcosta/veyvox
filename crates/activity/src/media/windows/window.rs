//! Titles of the windows of a player.

#![expect(
    unsafe_code,
    reason = "Windows lists windows only through its C interface"
)]

use windows::{
    Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{
            FindWindowExW, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
        },
    },
    core::PCWSTR,
};

use super::super::{Track, netease};

/// More windows than there are. Another program can move them while they are gone through.
const MOST: usize = 10_000;
/// Longer than any title a song is in.
const LONGEST: usize = 512;

/// The song in the title of a window of `NetEase`, which has these processes.
pub(super) fn song(processes: &[u32]) -> Option<Track> {
    let mut last = None;
    let windows = std::iter::from_fn(|| {
        // SAFETY: It takes a window or nothing. One that is gone meanwhile is an error.
        last = Some(unsafe { FindWindowExW(None, last, PCWSTR::null(), PCWSTR::null()) }.ok()?);
        last
    });

    windows
        .take(MOST)
        .filter(|window| processes.contains(&process_of(*window)))
        // SAFETY: Any number will do: what is no window is not visible.
        .filter(|window| unsafe { IsWindowVisible(*window) }.as_bool())
        .find_map(|window| netease::track(&title_of(window)))
}

fn process_of(window: HWND) -> u32 {
    let mut process = 0;
    // SAFETY: It writes only the number it is given.
    unsafe { GetWindowThreadProcessId(window, Some(&raw mut process)) };
    process
}

/// Windows keeps the titles of other programs itself, so this waits for nobody.
fn title_of(window: HWND) -> String {
    let mut title = [0; LONGEST];
    // SAFETY: It writes no more than there is space for.
    let length = unsafe { GetWindowTextW(window, &mut title) };
    let length = usize::try_from(length).unwrap_or_default();

    String::from_utf16_lossy(&title[..length])
}
