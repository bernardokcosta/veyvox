//! A named pipe that only one program can make.

use std::{
    ffi::OsString,
    hash::{DefaultHasher, Hash, Hasher},
    io,
    os::windows::io::AsRawHandle as _,
    time::Duration,
};

use tokio::{
    net::windows::named_pipe::{ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions},
    time::sleep,
};
use windows::Win32::{
    Foundation::{ERROR_PIPE_BUSY, HANDLE},
    System::Pipes::GetNamedPipeServerProcessId,
    UI::WindowsAndMessaging::AllowSetForegroundWindow,
};

pub(crate) struct Door {
    name: OsString,
    /// Always there, so that nobody else can make it.
    pipe: NamedPipeServer,
}

impl Door {
    /// `None` if another app has it.
    pub(crate) fn open(key: &str) -> io::Result<Option<Self>> {
        let name = name(key);
        let pipe = ServerOptions::new()
            .first_pipe_instance(true)
            .access_outbound(false)
            .create(&name);
        match pipe {
            Ok(pipe) => Ok(Some(Self { name, pipe })),
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub(crate) async fn next(&mut self) -> io::Result<NamedPipeServer> {
        self.pipe.connect().await?;
        let next = ServerOptions::new()
            .access_outbound(false)
            .create(&self.name)?;
        Ok(std::mem::replace(&mut self.pipe, next))
    }

    pub(crate) async fn knock(key: &str) -> io::Result<NamedPipeClient> {
        let name = name(key);
        loop {
            match ClientOptions::new().read(false).open(&name) {
                Ok(pipe) => {
                    let_to_the_front(&pipe);
                    return Ok(pipe);
                }
                // The other app is about to make the next one.
                Err(error) if is_busy(&error) => sleep(Duration::from_millis(20)).await,
                Err(error) => return Err(error),
            }
        }
    }
}

fn is_busy(error: &io::Error) -> bool {
    error.raw_os_error() == i32::try_from(ERROR_PIPE_BUSY.0).ok()
}

/// Pipes have one name on the whole computer, so everybody who uses it needs their own.
fn name(key: &str) -> OsString {
    let mut hasher = DefaultHasher::new();
    std::env::var_os("LOCALAPPDATA").hash(&mut hasher);
    format!(r"\\.\pipe\{key}-{:016x}", hasher.finish()).into()
}

/// Windows lets a program come to the front only if the one that was just started agrees.
fn let_to_the_front(pipe: &NamedPipeClient) {
    let mut process = 0;
    #[expect(unsafe_code, reason = "two calls to Windows")]
    // SAFETY: The pipe is open, and `process` lives longer than the call.
    let result = unsafe {
        GetNamedPipeServerProcessId(HANDLE(pipe.as_raw_handle()), &raw mut process)
            .and_then(|()| AllowSetForegroundWindow(process))
    };
    if let Err(error) = result {
        tracing::debug!(%error, "the app may stay behind other windows");
    }
}
