//! The end of this program.

/// Ends it at once. CEF does things when a process ends in the usual way that wait for each
/// other as long as it runs, and nothing here has to be put away: the other processes of
/// Chromium end by themselves without this one.
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "only the system can end a process without its own help"
)]
pub(crate) fn end(code: u8) -> ! {
    use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};

    // SAFETY: this process always has a handle to itself.
    let ended = unsafe { TerminateProcess(GetCurrentProcess(), code.into()) };
    tracing::error!(?ended, "the end does not come");
    std::process::abort()
}

/// Ends it at once. CEF does things when a process ends in the usual way that wait for each
/// other as long as it runs, and nothing here has to be put away: the other processes of
/// Chromium end by themselves without this one.
#[cfg(unix)]
#[expect(
    unsafe_code,
    reason = "only the system can end a process without its own help"
)]
pub(crate) fn end(code: u8) -> ! {
    // SAFETY: nothing runs after it that could miss what is not put away.
    unsafe { libc::_exit(code.into()) }
}
