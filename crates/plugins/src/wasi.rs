//! What a game's program finds in place of an operating system.
//!
//! The functions of WASI preview 1, which compilers of many languages expect. Those
//! for messages, time and chance work. All others exist, because programs often name
//! them without ever calling them, and say that there is no such thing here.

use std::{
    sync::OnceLock,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

use wasmtime::{Caller, Extern, ExternType, Func, Linker, Memory, Module, Store, Val, ValType};

use crate::guest::{Ending, Guest};

const PREVIEW_1: &str = "wasi_snapshot_preview1";

/// The numbers of WASI for how something went.
mod errno {
    pub const SUCCESS: i32 = 0;
    pub const BAD_FILE: i32 = 8;
    pub const FAULT: i32 = 21;
    pub const INVALID: i32 = 28;
    pub const IO: i32 = 29;
    pub const NOT_SUPPORTED: i32 = 52;
    pub const NOT_SEEKABLE: i32 = 70;
}

const STDIN: i32 = 0;
const STDOUT: i32 = 1;
const STDERR: i32 = 2;

const REAL_TIME: i32 = 0;
const MONOTONIC_TIME: i32 = 1;

/// More pieces of memory in one call make no sense.
const MAX_PIECES: usize = 1024;

type Outcome = wasmtime::Result<i32>;

/// Everything the module wants, or why that cannot be.
pub(crate) fn link(store: &mut Store<Guest>, module: &Module) -> wasmtime::Result<Linker<Guest>> {
    let mut linker = Linker::new(store.engine());
    linker
        .func_wrap(PREVIEW_1, "fd_read", read)?
        .func_wrap(PREVIEW_1, "fd_write", write)?
        .func_wrap(PREVIEW_1, "fd_fdstat_get", describe_file)?
        .func_wrap(PREVIEW_1, "fd_prestat_get", |_: i32, _: i32| {
            errno::BAD_FILE
        })?
        .func_wrap(PREVIEW_1, "fd_seek", |_: i32, _: i64, _: i32, _: i32| {
            errno::NOT_SEEKABLE
        })?
        .func_wrap(PREVIEW_1, "clock_time_get", time)?
        .func_wrap(PREVIEW_1, "random_get", random)?
        .func_wrap(PREVIEW_1, "args_sizes_get", nothing_to_get)?
        .func_wrap(PREVIEW_1, "args_get", |_: i32, _: i32| errno::SUCCESS)?
        .func_wrap(PREVIEW_1, "environ_sizes_get", nothing_to_get)?
        .func_wrap(PREVIEW_1, "environ_get", |_: i32, _: i32| errno::SUCCESS)?
        .func_wrap(PREVIEW_1, "sched_yield", || errno::SUCCESS)?
        .func_wrap(
            PREVIEW_1,
            "proc_exit",
            |code: i32| -> wasmtime::Result<()> { Err(wasmtime::Error::new(Ending::Exited(code))) },
        )?;

    for import in module.imports() {
        if import.module() != PREVIEW_1 || linker.get(&mut *store, PREVIEW_1, import.name()).is_ok()
        {
            continue;
        }
        let ExternType::Func(kind) = import.ty() else {
            continue;
        };
        let answers_a_number = matches!(kind.results().collect::<Vec<_>>()[..], [ValType::I32]);
        if answers_a_number {
            let missing = Func::new(&mut *store, kind, |_, _, results| {
                results[0] = Val::I32(errno::NOT_SUPPORTED);
                Ok(())
            });
            linker.define(&*store, PREVIEW_1, import.name(), missing)?;
        }
    }
    Ok(linker)
}

fn read(mut caller: Caller<'_, Guest>, file: i32, pieces: i32, count: i32, total: i32) -> Outcome {
    if file != STDIN {
        return Ok(errno::BAD_FILE);
    }
    if !caller.data().has_input() {
        caller.data_mut().wait()?;
    }

    let memory = memory(&mut caller)?;
    let (bytes, guest) = memory.data_and_store_mut(&mut caller);
    let Some(pieces) = pieces_of(bytes, pieces, count) else {
        return Ok(errno::FAULT);
    };
    let mut length = 0;
    for (start, size) in pieces {
        let Some(target) = bytes.get_mut(start..start.saturating_add(size)) else {
            return Ok(errno::FAULT);
        };
        length += guest.take_input(target);
    }
    Ok(put_number(bytes, total, length))
}

fn write(mut caller: Caller<'_, Guest>, file: i32, pieces: i32, count: i32, total: i32) -> Outcome {
    if file != STDOUT && file != STDERR {
        return Ok(errno::BAD_FILE);
    }

    let memory = memory(&mut caller)?;
    let (bytes, guest) = memory.data_and_store_mut(&mut caller);
    let Some(pieces) = pieces_of(bytes, pieces, count) else {
        return Ok(errno::FAULT);
    };
    let mut length = 0;
    for (start, size) in pieces {
        let Some(piece) = bytes.get(start..start.saturating_add(size)) else {
            return Ok(errno::FAULT);
        };
        if file == STDOUT {
            guest.take_output(piece)?;
        } else {
            guest.take_text(piece);
        }
        length += size;
    }
    Ok(put_number(bytes, total, length))
}

/// Says that the three files there are are no real ones.
fn describe_file(mut caller: Caller<'_, Guest>, file: i32, target: i32) -> Outcome {
    const CHARACTER_DEVICE: u8 = 2;
    const SIZE: usize = 24;

    if !(STDIN..=STDERR).contains(&file) {
        return Ok(errno::BAD_FILE);
    }
    let mut description = [0; SIZE];
    description[0] = CHARACTER_DEVICE;
    put(&mut caller, target, &description)
}

fn time(mut caller: Caller<'_, Guest>, clock: i32, _precision: i64, target: i32) -> Outcome {
    static START: OnceLock<Instant> = OnceLock::new();

    let time = match clock {
        REAL_TIME => SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default(),
        MONOTONIC_TIME => START.get_or_init(Instant::now).elapsed(),
        _ => return Ok(errno::INVALID),
    };
    let nanoseconds = u64::try_from(time.as_nanos()).unwrap_or(u64::MAX);
    put(&mut caller, target, &nanoseconds.to_le_bytes())
}

fn random(mut caller: Caller<'_, Guest>, target: i32, length: i32) -> Outcome {
    let memory = memory(&mut caller)?;
    let start = address(target);
    let Some(target) = memory
        .data_mut(&mut caller)
        .get_mut(start..start.saturating_add(address(length)))
    else {
        return Ok(errno::FAULT);
    };
    Ok(getrandom::fill(target).map_or(errno::IO, |()| errno::SUCCESS))
}

/// Neither arguments nor an environment.
fn nothing_to_get(mut caller: Caller<'_, Guest>, count: i32, size: i32) -> Outcome {
    match put(&mut caller, count, &[0; 4])? {
        errno::SUCCESS => put(&mut caller, size, &[0; 4]),
        failed => Ok(failed),
    }
}

fn memory(caller: &mut Caller<'_, Guest>) -> wasmtime::Result<Memory> {
    caller
        .get_export("memory")
        .and_then(Extern::into_memory)
        .ok_or_else(|| wasmtime::Error::new(Ending::Crashed("it has no memory".to_owned())))
}

/// Where the pieces of memory are that a call works with: pairs of address and length.
fn pieces_of(bytes: &[u8], start: i32, count: i32) -> Option<Vec<(usize, usize)>> {
    const PAIR: usize = 8;

    let count = address(count);
    if count > MAX_PIECES {
        return None;
    }
    let start = address(start);
    let list = bytes.get(start..start.checked_add(count * PAIR)?)?;
    let (pairs, _) = list.as_chunks::<4>();
    let (pairs, _) = pairs.as_chunks::<2>();
    Some(
        pairs
            .iter()
            .map(|pair| pair.map(|number| u32::from_le_bytes(number) as usize))
            .map(|[start, size]| (start, size))
            .collect(),
    )
}

fn put(caller: &mut Caller<'_, Guest>, target: i32, value: &[u8]) -> Outcome {
    let memory = memory(caller)?;
    Ok(put_bytes(memory.data_mut(caller), target, value))
}

fn put_number(bytes: &mut [u8], target: i32, number: usize) -> i32 {
    let number = u32::try_from(number).unwrap_or(u32::MAX);
    put_bytes(bytes, target, &number.to_le_bytes())
}

fn put_bytes(bytes: &mut [u8], target: i32, value: &[u8]) -> i32 {
    let start = address(target);
    bytes
        .get_mut(start..start.saturating_add(value.len()))
        .map_or(errno::FAULT, |target| {
            target.copy_from_slice(value);
            errno::SUCCESS
        })
}

/// Addresses are unsigned, but arrive as signed numbers.
const fn address(number: i32) -> usize {
    number.cast_unsigned() as usize
}
