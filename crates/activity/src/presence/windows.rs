//! Named pipes of Windows. Only who is signed in can open them, and none from elsewhere.

use std::{
    future::{Ready, ready},
    io,
};

use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};

/// The name of a pipe.
pub(crate) type Place = String;

pub(super) fn places(name: &str) -> Vec<Place> {
    (0..super::NAMES)
        .map(|number| format!(r"\\.\pipe\{name}-{number}"))
        .collect()
}

pub(super) struct Listener {
    name: Place,
    /// The one the next program connects to. There is always one, or the name would be
    /// free for others.
    free: NamedPipeServer,
}

impl Listener {
    /// Nothing if another program has the name.
    pub(super) fn open(name: Place) -> Ready<Option<Self>> {
        let free = ServerOptions::new().first_pipe_instance(true).create(&name);

        ready(free.ok().map(|free| Self { name, free }))
    }

    pub(super) async fn next(&mut self) -> io::Result<NamedPipeServer> {
        self.free.connect().await?;
        let free = ServerOptions::new().create(&self.name)?;

        Ok(std::mem::replace(&mut self.free, free))
    }
}
