//! Talks to the sound server.

use std::{
    collections::VecDeque,
    env,
    ffi::CString,
    fs,
    io::{self, ErrorKind, Read, Write},
    net::Shutdown,
    os::unix::net::UnixStream,
    path::PathBuf,
    time::{Duration, Instant},
};

use pulseaudio::protocol::{
    AuthParams, AuthReply, Command, CommandReply, CommandTag, DESCRIPTOR_SIZE, MAX_VERSION,
    MIN_VERSION, Prop, Props, ProtocolError, SetClientNameReply, SubscriptionEvent,
    SubscriptionMask, TagStructReader, read_ack_message, read_descriptor, read_reply_message,
    write_command_message,
};

use crate::worker::{Stop, Waking};

/// How long the server may take to answer. It answers within a millisecond, but a busy
/// computer that just started can take much longer.
const PATIENCE: Duration = Duration::from_secs(5);
/// What a server has to send at once, at most. Real messages have some kilobytes.
const LONGEST: usize = 16 * 1024 * 1024;
/// The size every server expects. It is only looked at if the server runs for somebody else.
const COOKIE: usize = 256;
/// The number of messages that are about no stream.
const CONTROL: u32 = u32::MAX;

/// Something the server sent without being asked.
pub(super) enum Message<'a> {
    /// What a stream recorded.
    Sound { channel: u32, bytes: &'a [u8] },
    /// So many bytes of sound are wanted.
    Wanted(u32),
    /// The server ended a stream.
    Killed(u32),
    /// Something that was subscribed to.
    Changed(SubscriptionEvent),
}

pub(super) struct Connection {
    socket: UnixStream,
    version: u16,
    asked: u32,
    chunk: Box<[u8]>,
    unread: Vec<u8>,
    /// What came while an answer was waited for.
    later: VecDeque<Vec<u8>>,
    current: Vec<u8>,
    outgoing: Vec<u8>,
}

impl Connection {
    pub(super) fn open() -> Result<Self, ProtocolError> {
        // Nobody can hear or play anything without it: there are no devices.
        let missing = || ProtocolError::ServerError(pulseaudio::protocol::PulseError::NoEntity);
        let places = places(|name| env::var(name).ok());
        let socket = places
            .iter()
            .find_map(|place| UnixStream::connect(place).ok())
            .ok_or_else(missing)?;
        socket.set_write_timeout(Some(PATIENCE))?;
        let mut connection = Self {
            socket,
            version: MAX_VERSION,
            asked: 0,
            chunk: vec![0; 64 * 1024].into(),
            unread: Vec::new(),
            later: VecDeque::new(),
            current: Vec::new(),
            outgoing: Vec::new(),
        };

        let AuthReply { version, .. } = connection.ask(&Command::Auth(AuthParams {
            version: MAX_VERSION,
            supports_shm: false,
            supports_memfd: false,
            cookie: cookie(),
        }))?;
        if version < MIN_VERSION {
            return Err(ProtocolError::UnsupportedVersion(version));
        }
        connection.version = version.min(MAX_VERSION);
        connection.ask::<SetClientNameReply>(&Command::SetClientName(own_name()))?;
        Ok(connection)
    }

    /// Ends all waiting as soon as somebody wants it to stop.
    pub(super) fn until<'a>(&self, stop: &'a Stop) -> Result<Waking<'a>, ProtocolError> {
        let socket = self.socket.try_clone()?;
        Ok(stop.waking(move || {
            // It is already closed if this fails.
            let _ = socket.shutdown(Shutdown::Both);
        }))
    }

    /// Asks the server something.
    pub(super) fn ask<T: CommandReply>(&mut self, command: &Command) -> Result<T, ProtocolError> {
        self.exchange(command)?;
        let (_, reply) = read_reply_message(&mut &self.current[..], self.version)?;
        Ok(reply)
    }

    /// Tells the server something that it only confirms.
    pub(super) fn tell(&mut self, command: &Command) -> Result<(), ProtocolError> {
        self.exchange(command)?;
        read_ack_message(&mut &self.current[..]).map(drop)
    }

    /// Asks to be told when something changes.
    pub(super) fn subscribe(&mut self, to: SubscriptionMask) -> Result<(), ProtocolError> {
        self.tell(&Command::Subscribe(to))
    }

    /// The next message, if one comes in time.
    pub(super) fn next(&mut self, time: Duration) -> Result<Option<Message<'_>>, ProtocolError> {
        let until = Instant::now() + time;
        loop {
            if let Some(message) = self.later.pop_front() {
                self.current = message;
            } else if !self.read(until)? {
                return Ok(None);
            }

            let mut rest = &self.current[..];
            let channel = read_descriptor(&mut rest)?.channel;
            if channel != CONTROL {
                return Ok(Some(Message::Sound {
                    channel,
                    bytes: &self.current[DESCRIPTOR_SIZE..],
                }));
            }

            match Command::read_tag_prefixed(&mut rest, self.version) {
                Ok((_, Command::Request(wanted))) => {
                    return Ok(Some(Message::Wanted(wanted.length)));
                }
                Ok((_, Command::PlaybackStreamKilled(of) | Command::RecordStreamKilled(of))) => {
                    return Ok(Some(Message::Killed(of)));
                }
                Ok((_, Command::SubscribeEvent(event))) => {
                    return Ok(Some(Message::Changed(event)));
                }
                // Nothing has to be done after an underrun, or when a device sleeps.
                Ok((_, command)) => tracing::trace!(command = ?command.tag(), "not needed"),
                // A newer server can say things that nobody here has to know.
                Err(ProtocolError::Io(error)) => return Err(error.into()),
                Err(error) => tracing::trace!(%error, "a message of the sound server is skipped"),
            }
        }
    }

    /// Gives sound to a stream.
    pub(super) fn play(&mut self, channel: u32, samples: &[f32]) -> Result<(), ProtocolError> {
        let length = u32::try_from(size_of_val(samples)).unwrap_or(u32::MAX);
        self.outgoing.clear();
        self.outgoing.extend(length.to_be_bytes());
        self.outgoing.extend(channel.to_be_bytes());
        // It goes after what the stream has already.
        self.outgoing.extend([0; 12]);
        self.outgoing
            .extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
        self.socket.write_all(&self.outgoing)?;
        Ok(())
    }

    /// Sends something and leaves the answer in `current`.
    fn exchange(&mut self, command: &Command) -> Result<(), ProtocolError> {
        self.asked = self.asked.wrapping_add(1);
        write_command_message(&mut self.socket, self.asked, command, self.version)?;
        let until = Instant::now() + PATIENCE;
        loop {
            if !self.read(until)? {
                return Err(ProtocolError::Timeout);
            }
            if self.is_answer() {
                return Ok(());
            }
            self.later.push_back(std::mem::take(&mut self.current));
        }
    }

    /// Whether `current` is the answer to the last question.
    fn is_answer(&self) -> bool {
        let mut rest = &self.current[..];
        if !read_descriptor(&mut rest).is_ok_and(|of| of.channel == CONTROL) {
            return false;
        }
        let mut reader = TagStructReader::new(&mut rest, self.version);
        let kind = reader.read_enum::<CommandTag>();
        matches!(kind, Ok(CommandTag::Reply | CommandTag::Error))
            && reader.read_u32().is_ok_and(|number| number == self.asked)
    }

    /// Reads one message into `current`. `false` if it does not come in time.
    fn read(&mut self, until: Instant) -> Result<bool, ProtocolError> {
        loop {
            if let Some(length) = self.whole()? {
                self.current.clear();
                self.current.extend(self.unread.drain(..length));
                return Ok(true);
            }

            // No time at all would mean to wait for ever.
            let left = until.saturating_duration_since(Instant::now());
            self.socket
                .set_read_timeout(Some(left.max(Duration::from_millis(1))))?;
            match self.socket.read(&mut self.chunk) {
                Ok(0) => return Err(io::Error::from(ErrorKind::UnexpectedEof).into()),
                Ok(count) => self.unread.extend_from_slice(&self.chunk[..count]),
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error)
                    if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
                {
                    return Ok(false);
                }
                Err(error) => return Err(error.into()),
            }
        }
    }

    /// The length of the next message, if all of it is there.
    fn whole(&self) -> Result<Option<usize>, ProtocolError> {
        if self.unread.len() < DESCRIPTOR_SIZE {
            return Ok(None);
        }
        let length = DESCRIPTOR_SIZE + read_descriptor(&mut &self.unread[..])?.length as usize;
        if length > LONGEST {
            return Err(ProtocolError::Invalid("a message is too long".into()));
        }
        Ok((self.unread.len() >= length).then_some(length))
    }
}

/// Where the server can be, the most likely place first.
fn places(variable: impl Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    let mut places = Vec::new();
    for server in variable("PULSE_SERVER")
        .iter()
        .flat_map(|all| all.split_whitespace())
    {
        // It can be meant for one computer only: `{id of the computer}unix:/path`.
        let address = server.rsplit('}').next().unwrap_or(server);
        let path = address.strip_prefix("unix:").unwrap_or(address);
        if path.starts_with('/') {
            places.push(path.into());
        }
    }
    let rest = [
        ("PULSE_RUNTIME_PATH", "native"),
        ("XDG_RUNTIME_DIR", "pulse/native"),
    ];
    for (name, path) in rest {
        places.extend(variable(name).map(|directory| PathBuf::from(directory).join(path)));
    }
    places
}

fn cookie() -> Vec<u8> {
    let home = env::home_dir().unwrap_or_default();
    [
        env::var_os("PULSE_COOKIE").map(PathBuf::from),
        Some(home.join(".config/pulse/cookie")),
        Some(home.join(".pulse-cookie")),
    ]
    .into_iter()
    .flatten()
    .find_map(|path| fs::read(path).ok().filter(|cookie| cookie.len() == COOKIE))
    .unwrap_or_else(|| vec![0; COOKIE])
}

/// What the settings of the system show, and what tells this program from others.
fn own_name() -> Props {
    let program = env::current_exe()
        .ok()
        .and_then(|path| CString::new(path.file_stem()?.to_str()?).ok())
        .unwrap_or_default();
    let mut props = Props::new();
    props.set(Prop::ApplicationName, &program);
    props.set(Prop::ApplicationProcessBinary, &program);
    let id = CString::new(std::process::id().to_string()).unwrap_or_default();
    props.set(Prop::ApplicationProcessId, id);
    props
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::of_the_session(&[("XDG_RUNTIME_DIR", "/run/1")], &["/run/1/pulse/native"])]
    #[case::told(
        &[("PULSE_SERVER", "unix:/a"), ("XDG_RUNTIME_DIR", "/run/1")],
        &["/a", "/run/1/pulse/native"]
    )]
    #[case::many(&[("PULSE_SERVER", "{3f}unix:/a tcp:192.0.2.1 /b")], &["/a", "/b"])]
    #[case::elsewhere(&[("PULSE_RUNTIME_PATH", "/p")], &["/p/native"])]
    #[case::nowhere(&[], &[])]
    fn the_server_is_looked_for(#[case] variables: &[(&str, &str)], #[case] expected: &[&str]) {
        let found = places(|name| {
            let of = variables.iter().find(|(of, _)| *of == name);
            of.map(|(_, value)| (*value).to_owned())
        });

        assert_eq!(
            found,
            expected.iter().map(PathBuf::from).collect::<Vec<_>>()
        );
    }
}
