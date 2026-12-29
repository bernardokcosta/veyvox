//! Processes of macOS.

#![expect(
    unsafe_code,
    reason = "macOS lists processes only through its C interface"
)]

use std::{
    ffi::{OsString, c_int, c_void},
    os::unix::ffi::OsStringExt,
    path::PathBuf,
};

use super::Process;

/// Processes that can start between counting them and listing them.
const MORE: usize = 64;

pub(crate) fn list() -> Vec<Process> {
    ids().into_iter().filter_map(find).collect()
}

pub(crate) fn find(id: u32) -> Option<Process> {
    let program = program_of(id)?;
    let name = program.file_name()?.to_string_lossy().into_owned();

    Some(Process::named(id, name).with_program(program))
}

pub(crate) fn program_of(id: u32) -> Option<PathBuf> {
    let mut path = vec![0_u8; usize::try_from(libc::PROC_PIDPATHINFO_MAXSIZE).ok()?];
    // SAFETY: It writes at most as many bytes as the path has space for.
    let length = unsafe {
        libc::proc_pidpath(
            c_int::try_from(id).ok()?,
            path.as_mut_ptr().cast::<c_void>(),
            u32::try_from(path.len()).ok()?,
        )
    };
    path.truncate(usize::try_from(length).ok().filter(|length| *length > 0)?);

    Some(PathBuf::from(OsString::from_vec(path)))
}

/// Only the processes of who runs this program.
pub(crate) fn own() -> Vec<Process> {
    // SAFETY: It only tells a number.
    let user = unsafe { libc::getuid() };
    let ids = ids().into_iter().filter(|id| user_of(*id) == Some(user));

    ids.filter_map(find).collect()
}

fn ids() -> Vec<u32> {
    // SAFETY: Without space to write to it only counts.
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    let mut ids: Vec<libc::pid_t> = vec![0; usize::try_from(count).unwrap_or_default() + MORE];
    let size = c_int::try_from(size_of_val(ids.as_slice())).unwrap_or_default();
    // SAFETY: It writes at most as many bytes as there is space for.
    let count = unsafe { libc::proc_listallpids(ids.as_mut_ptr().cast::<c_void>(), size) };
    ids.truncate(usize::try_from(count).unwrap_or_default());
    ids.sort_unstable();

    let ids = ids.into_iter().filter_map(|id| u32::try_from(id).ok());
    ids.filter(|id| *id > 0).collect()
}

fn user_of(id: u32) -> Option<libc::uid_t> {
    let size = c_int::try_from(size_of::<libc::proc_bsdinfo>()).ok()?;
    let mut about = std::mem::MaybeUninit::<libc::proc_bsdinfo>::zeroed();
    // SAFETY: It writes at most what is asked for, and tells how much it wrote.
    let written = unsafe {
        libc::proc_pidinfo(
            c_int::try_from(id).ok()?,
            libc::PROC_PIDTBSDINFO,
            0,
            about.as_mut_ptr().cast::<c_void>(),
            size,
        )
    };

    // SAFETY: It is made of numbers and was zero before.
    (written == size).then(|| unsafe { about.assume_init() }.pbi_uid)
}
