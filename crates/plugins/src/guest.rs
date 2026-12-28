//! What belongs to one running game: its messages and its limits.

use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use serde_json::value::RawValue;
use tokio::sync::{mpsc, oneshot};
use wasmtime::ResourceLimiter;

use crate::{
    Host, Limits, MAX_FRAME, Thrown,
    clock::{Clock, Working},
    message::{FromGame, HEADER, Kind, ToGame, frame, length_of},
};

/// The largest line a game can print, in bytes. The rest is cut off.
const MAX_LINE: usize = 1000;
/// How many lines are kept of each call.
const MAX_LINES: usize = 20;
/// How many tables of functions a module can have, and how large they can be.
const MAX_TABLES: usize = 16;
const MAX_TABLE: usize = 100_000;

/// Why a game does not run any more. The text is for admins.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[expect(missing_docs, reason = "the texts say it")]
pub enum Ending {
    #[error("it was stopped")]
    Stopped,
    #[error("it took too long to answer")]
    TooSlow,
    #[error("it needs more memory than it may use")]
    OutOfMemory,
    #[error("it ended by itself (code {0})")]
    Exited(i32),
    #[error("it does not keep to the messages: {0}")]
    BadMessage(String),
    #[error("it crashed: {0}")]
    Crashed(String),
}

/// What a game has to do next.
pub(crate) enum Request {
    Call {
        message: Vec<u8>,
        /// How long the game may work on it.
        limit: Duration,
        answer: oneshot::Sender<Answer>,
    },
    /// There are no more calls.
    Stop,
}

pub(crate) type Answer = Result<Box<RawValue>, Thrown>;

pub(crate) struct Guest {
    host: Arc<dyn Host>,
    requests: mpsc::Receiver<Request>,
    current: Option<oneshot::Sender<Answer>>,
    /// What the game did not read yet.
    input: Vec<u8>,
    read: usize,
    /// What it wrote and what is no whole message yet.
    output: Vec<u8>,
    line: Vec<u8>,
    lines: usize,
    max_memory: usize,
    memory: Arc<AtomicUsize>,
    clock: Arc<Clock>,
    working: Option<Working>,
    /// When it has to be done with what it works on.
    deadline: Instant,
    /// How long it may go on after the last call.
    grace: Duration,
    is_over: bool,
}

impl Guest {
    /// A game that is about to start, which counts as working.
    pub(crate) fn new(
        host: Arc<dyn Host>,
        requests: mpsc::Receiver<Request>,
        input: Vec<u8>,
        limits: Limits,
        memory: Arc<AtomicUsize>,
        clock: Arc<Clock>,
    ) -> Self {
        Self {
            host,
            requests,
            current: None,
            input,
            read: 0,
            output: Vec::new(),
            line: Vec::new(),
            lines: 0,
            max_memory: limits.memory,
            memory,
            working: Some(clock.work()),
            clock,
            deadline: Instant::now() + limits.start,
            grace: limits.stop,
            is_over: false,
        }
    }

    pub(crate) fn has_input(&self) -> bool {
        self.read < self.input.len()
    }

    /// Fills `target` with what comes next. Returns how much that was.
    pub(crate) fn take_input(&mut self, target: &mut [u8]) -> usize {
        let rest = &self.input[self.read..];
        let length = rest.len().min(target.len());
        target[..length].copy_from_slice(&rest[..length]);
        self.read += length;
        length
    }

    /// Fails once the game worked for too long.
    pub(crate) fn check_time(&self) -> Result<(), Ending> {
        if Instant::now() < self.deadline {
            Ok(())
        } else {
            Err(Ending::TooSlow)
        }
    }

    /// Whether there are no more calls, so that the game should end.
    pub(crate) const fn is_over(&self) -> bool {
        self.is_over
    }

    /// Waits for the next call. There is no input afterwards if there are no more.
    pub(crate) fn wait(&mut self) -> Result<(), Ending> {
        if self.is_over {
            return Err(Ending::Stopped);
        }
        if self.current.is_some() {
            return Err(Ending::BadMessage(
                "it reads instead of answering".to_owned(),
            ));
        }
        if !self.output.is_empty() {
            return Err(Ending::BadMessage("it stopped within a message".to_owned()));
        }
        self.print_line();
        self.lines = 0;
        // Memory that one large message needed is not kept.
        self.give(Vec::new());
        self.output = Vec::new();

        self.working = None;
        let request = self.requests.blocking_recv().unwrap_or(Request::Stop);
        self.working = Some(self.clock.work());
        let limit = match request {
            Request::Call {
                message,
                limit,
                answer,
            } => {
                self.give(message);
                self.current = Some(answer);
                limit
            }
            Request::Stop => {
                self.is_over = true;
                self.grace
            }
        };
        self.deadline = Instant::now() + limit;
        Ok(())
    }

    fn give(&mut self, message: Vec<u8>) {
        self.input = message;
        self.read = 0;
    }

    /// The game wrote something, which may be a part of a message or several.
    pub(crate) fn take_output(&mut self, bytes: &[u8]) -> Result<(), Ending> {
        self.output.extend(bytes);
        while let Some(length) = length_of(&self.output).map_err(bad_message)? {
            if self.output.len() < HEADER + length {
                break;
            }
            let rest = self.output.split_off(HEADER + length);
            let whole = std::mem::replace(&mut self.output, rest);
            self.handle(&whole[HEADER..])?;
        }
        Ok(())
    }

    fn handle(&mut self, message: &[u8]) -> Result<(), Ending> {
        let message: FromGame = serde_json::from_slice(message).map_err(bad_message)?;
        if self.current.is_none() {
            return Err(Ending::BadMessage("it was not asked".to_owned()));
        }

        let answer = match message.kind {
            Kind::Call => return self.answer_call(&message.method, message.args),
            Kind::Return => Ok(message.value.unwrap_or_else(|| RawValue::NULL.to_owned())),
            Kind::Throw => Err(Thrown {
                name: message.name.into(),
                message: message.message,
            }),
        };
        if let Some(current) = self.current.take() {
            // Whoever asked may have gone away.
            let _ = current.send(answer);
        }
        Ok(())
    }

    fn answer_call(
        &mut self,
        method: &str,
        arguments: Vec<serde_json::Value>,
    ) -> Result<(), Ending> {
        if self.has_input() {
            return Err(Ending::BadMessage(
                "it asks without reading the answer".to_owned(),
            ));
        }

        let too_long = || Thrown::new("the answer is too long");
        let answer = self
            .host
            .call(method, arguments)
            .and_then(|value| encode(&ToGame::<()>::Return { value }).map_err(|_| too_long()));
        let message = match answer {
            Ok(message) => message,
            Err(Thrown { name, message }) => encode(&ToGame::<()>::Throw {
                name: &name,
                message: &message,
            })
            .map_err(bad_message)?,
        };
        self.give(message);
        Ok(())
    }

    /// The game wrote text for people.
    pub(crate) fn take_text(&mut self, bytes: &[u8]) {
        for part in bytes.split_inclusive(|byte| *byte == b'\n') {
            let room = MAX_LINE.saturating_sub(self.line.len());
            self.line
                .extend(part.iter().filter(|byte| **byte != b'\n').take(room));
            if part.ends_with(b"\n") {
                self.print_line();
            }
        }
    }

    fn print_line(&mut self) {
        let line = std::mem::take(&mut self.line);
        if line.is_empty() {
            return;
        }
        if self.lines < MAX_LINES {
            self.host.print(&String::from_utf8_lossy(&line));
        }
        self.lines += 1;
    }
}

pub(crate) fn encode(message: &impl serde::Serialize) -> Result<Vec<u8>, String> {
    let text = serde_json::to_vec(message).map_err(|error| error.to_string())?;
    frame(&text).map_err(|error| error.to_string())
}

fn bad_message(error: impl std::fmt::Display) -> Ending {
    Ending::BadMessage(error.to_string())
}

impl ResourceLimiter for Guest {
    fn memory_growing(
        &mut self,
        _: usize,
        desired: usize,
        _: Option<usize>,
    ) -> wasmtime::Result<bool> {
        if desired > self.max_memory {
            Err(wasmtime::Error::new(Ending::OutOfMemory))
        } else {
            self.memory.store(desired, Ordering::Relaxed);
            Ok(true)
        }
    }

    fn table_growing(
        &mut self,
        _: usize,
        desired: usize,
        _: Option<usize>,
    ) -> wasmtime::Result<bool> {
        Ok(desired <= MAX_TABLE)
    }

    fn instances(&self) -> usize {
        1
    }

    fn memories(&self) -> usize {
        1
    }

    fn tables(&self) -> usize {
        MAX_TABLES
    }
}

const _: () = assert!(MAX_FRAME < u32::MAX as usize);
