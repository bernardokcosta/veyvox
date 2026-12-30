//! Processes of Windows.
//!
//! The list has names and nothing else, which one call tells for all of them. Where a
//! program is takes opening its process, so that is only asked for what it is needed for.

#![expect(
    unsafe_code,
    reason = "Windows lists processes only through its C interface"
)]

use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};

use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE},
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                TH32CS_SNAPPROCESS,
            },
            RemoteDesktop::ProcessIdToSessionId,
            Threading::{
                GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
            },
        },
    },
    core::PWSTR,
};

use super::Process;

/// As long as a path can be on Windows.
const LONGEST: usize = 32_768;

/// Closes what Windows opened.
struct Opened(HANDLE);

impl Drop for Opened {
    fn drop(&mut self) {
        // SAFETY: It was opened by us and is closed only here.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

pub(crate) fn list() -> Vec<Process> {
    // SAFETY: It takes only numbers.
    let all = match unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) } {
        Ok(all) => Opened(all),
        Err(error) => {
            tracing::warn!(%error, "processes are not listed");
            return Vec::new();
        }
    };

    let mut entry = PROCESSENTRY32W {
        dwSize: u32::try_from(size_of::<PROCESSENTRY32W>()).unwrap_or_default(),
        ..PROCESSENTRY32W::default()
    };
    // SAFETY: The list is open and the entry says how large it is.
    let mut found = unsafe { Process32FirstW(all.0, &raw mut entry) };
    let mut processes = Vec::new();
    while found.is_ok() {
        let end = entry.szExeFile.iter().position(|letter| *letter == 0);
        let name = String::from_utf16_lossy(&entry.szExeFile[..end.unwrap_or_default()]);
        if !name.is_empty() {
            processes.push(Process::named(entry.th32ProcessID, name));
        }
        // SAFETY: As above.
        found = unsafe { Process32NextW(all.0, &raw mut entry) };
    }

    processes
}

pub(crate) fn find(id: u32) -> Option<Process> {
    let program = program_of(id)?;
    let name = program.file_name()?.to_string_lossy().into_owned();

    Some(Process::named(id, name).with_program(program))
}

pub(crate) fn program_of(id: u32) -> Option<PathBuf> {
    // SAFETY: It takes only numbers.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id) };
    let process = Opened(process.ok()?);
    let mut path = vec![0; LONGEST];
    let mut length = u32::try_from(path.len()).ok()?;
    // SAFETY: The process is open, and the text has as much space as is said.
    unsafe {
        QueryFullProcessImageNameW(
            process.0,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &raw mut length,
        )
    }
    .ok()?;

    let path = path.get(..usize::try_from(length).ok()?)?;
    Some(PathBuf::from(OsString::from_wide(path)))
}

/// Only the processes of who sits at the computer, and only those that can be looked at.
pub(crate) fn own() -> Vec<Process> {
    // SAFETY: It takes nothing.
    let ours = session_of(unsafe { GetCurrentProcessId() });
    let mut processes = list();
    processes.retain_mut(|process| {
        let is_ours = ours.is_some() && session_of(process.id) == ours;
        process.program = is_ours.then(|| program_of(process.id)).flatten();
        process.program.is_some()
    });
    processes
}

fn session_of(id: u32) -> Option<u32> {
    let mut session = 0;
    // SAFETY: It writes only the number it is given.
    unsafe { ProcessIdToSessionId(id, &raw mut session) }.ok()?;
    Some(session)
}
