//! Which devices the sound server has, and when that changes.

use std::{
    ffi::{CStr, CString},
    time::Duration,
};

use pulseaudio::protocol::{
    Command, DEFAULT_SINK, DEFAULT_SOURCE, GetSinkInfo, GetSourceInfo, ProtocolError, PulseError,
    ServerInfo, SinkInfo, SinkInfoList, SourceInfo, SourceInfoList, SubscriptionMask,
};

use super::{connection::Connection, problem};
use crate::{
    Problem,
    devices::{Device, Devices, SETTLED},
    worker::Stop,
};

/// Nothing has to be done when it is over.
const LONG: Duration = Duration::from_hours(1);

pub(crate) fn devices() -> Result<Devices, Problem> {
    let list = || {
        let mut server = Connection::open()?;
        let known: ServerInfo = server.ask(&Command::GetServerInfo)?;
        let sources: SourceInfoList = server.ask(&Command::GetSourceInfoList)?;
        let sinks: SinkInfoList = server.ask(&Command::GetSinkInfoList)?;
        Ok(Devices {
            microphones: sources
                .iter()
                .filter(|source| is_microphone(source))
                .map(|source| {
                    let default = known.default_source_name.as_deref();
                    device(&source.name, source.description.as_deref(), default)
                })
                .collect(),
            speakers: sinks
                .iter()
                .map(|sink| {
                    let default = known.default_sink_name.as_deref();
                    device(&sink.name, sink.description.as_deref(), default)
                })
                .collect(),
        })
    };
    list().map_err(|error| problem(&error))
}

/// Calls `changed` whenever something may be different, also at once, until it is stopped.
pub(crate) fn watch(stop: &Stop, changed: &mut dyn FnMut()) -> Result<(), Problem> {
    let mut watch = || {
        let mut server = Connection::open()?;
        let _waking = server.until(stop)?;
        server.subscribe(
            SubscriptionMask::SINK | SubscriptionMask::SOURCE | SubscriptionMask::SERVER,
        )?;
        while !stop.is_wanted() {
            // The first time there may have been a change before this watched.
            changed();
            while server.next(LONG)?.is_none() {}
            stop.pause(SETTLED);
            // What came meanwhile is seen now.
            while server.next(Duration::ZERO)?.is_some() {}
        }
        Ok(())
    };
    let result = watch();
    if stop.is_wanted() {
        return Ok(());
    }
    result.map_err(|error| problem(&error))
}

/// The microphone with this name, or the one of the system.
pub(super) fn microphone(
    server: &mut Connection,
    name: Option<&str>,
) -> Result<SourceInfo, ProtocolError> {
    let source = server.ask(&Command::GetSourceInfo(GetSourceInfo {
        index: None,
        name: Some(name_or(name, DEFAULT_SOURCE)?),
    }))?;
    // Without a microphone the server offers what the speakers play.
    if is_microphone(&source) {
        Ok(source)
    } else {
        Err(missing())
    }
}

/// The speakers with this name, or those of the system.
pub(super) fn speakers(
    server: &mut Connection,
    name: Option<&str>,
) -> Result<SinkInfo, ProtocolError> {
    server.ask(&Command::GetSinkInfo(GetSinkInfo {
        index: None,
        name: Some(name_or(name, DEFAULT_SINK)?),
    }))
}

fn is_microphone(source: &SourceInfo) -> bool {
    source.monitor_of_sink_index.is_none()
}

/// The error for something that is not there.
pub(super) const fn missing() -> ProtocolError {
    ProtocolError::ServerError(PulseError::NoEntity)
}

fn name_or(name: Option<&str>, default: &CStr) -> Result<CString, ProtocolError> {
    match name {
        Some(name) => CString::new(name).map_err(|_| missing()),
        None => Ok(default.into()),
    }
}

fn device(name: &CStr, description: Option<&CStr>, default: Option<&CStr>) -> Device {
    Device {
        id: name.to_string_lossy().into(),
        name: description.unwrap_or(name).to_string_lossy().into(),
        is_default: default == Some(name),
    }
}
