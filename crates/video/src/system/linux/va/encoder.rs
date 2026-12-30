//! An encoder of the graphics card, on a thread of its own.

use std::{
    sync::{Arc, mpsc},
    thread::{self, JoinHandle},
};

use super::{display::Refused, session::Session};
use crate::{
    CodecError, Encoded, Encoder, EncoderOutput, EncoderSetup, Picture, Profile, Stamp,
    inbox::{Inbox, Task, Waiting},
    steady::for_steady_pictures,
};

/// Pictures are encoded one by one: an encoder takes a few milliseconds for each.
const MOST_INSIDE: u32 = 1;

pub(super) struct CardEncoder {
    name: String,
    profile: Profile,
    running: Option<Running>,
}

struct Running {
    inbox: Arc<Inbox>,
    output: Arc<dyn EncoderOutput>,
    /// Pictures per second it was made for.
    rate: u32,
    thread: Option<JoinHandle<()>>,
}

impl CardEncoder {
    pub(super) fn new(name: String, profile: Profile) -> Self {
        Self {
            name,
            profile,
            running: None,
        }
    }
}

impl Encoder for CardEncoder {
    fn name(&self) -> String {
        self.name.clone()
    }

    fn is_hardware(&self) -> bool {
        true
    }

    fn start(
        &mut self,
        setup: &EncoderSetup,
        output: Arc<dyn EncoderOutput>,
    ) -> Result<(), CodecError> {
        self.stop();
        let setup = EncoderSetup {
            profile: self.profile,
            rate: setup.rate.max(1),
            ..*setup
        };
        if setup.size != setup.size.even() {
            return Err(CodecError::Unsupported("a picture with an odd side"));
        }

        let inbox = Arc::new(Inbox::default());
        let (tell, told) = mpsc::sync_channel(1);
        let of_thread = (Arc::clone(&inbox), Arc::clone(&output));
        let thread = thread::Builder::new()
            .name("encoder".into())
            .spawn(move || {
                let (inbox, output) = of_thread;
                match Session::open(&setup) {
                    Ok(session) => {
                        // Whoever started it waits for this.
                        let _ = tell.send(Ok(()));
                        work(session, &setup, &inbox, &*output);
                    }
                    Err(error) => {
                        let _ = tell.send(Err(error));
                    }
                }
            })
            .map_err(|error| CodecError::Failed(error.to_string()))?;
        let opened = told.recv();
        self.running = Some(Running {
            inbox,
            output,
            rate: setup.rate,
            thread: Some(thread),
        });
        let opened = opened.unwrap_or_else(|_| Err(Refused::new("the encoder", "it ended")));
        opened.map_err(|error| {
            self.stop();
            CodecError::Failed(error.to_string())
        })
    }

    fn encode(
        &mut self,
        picture: Arc<dyn Picture>,
        stamp: Stamp,
        is_key: bool,
    ) -> Result<(), CodecError> {
        let running = self
            .running
            .as_ref()
            .ok_or(CodecError::Unsupported("to encode before it started"))?;
        let late = running.inbox.offer(Waiting {
            picture,
            stamp,
            is_key,
        })?;
        if let Some(late) = late {
            running.output.dropped(late);
        }
        Ok(())
    }

    fn set_rate(&mut self, bitrate: u32, rate: f64) {
        if let Some(running) = &self.running {
            running
                .inbox
                .set_rate(for_steady_pictures(bitrate, rate, running.rate));
        }
    }

    fn stop(&mut self) {
        self.running = None;
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.inbox.stop();
        if self.thread.take().is_some_and(|one| one.join().is_err()) {
            tracing::error!("the thread of an encoder failed");
        }
    }
}

/// Works until it is told to stop or something fails.
fn work(mut session: Session, setup: &EncoderSetup, inbox: &Inbox, output: &dyn EncoderOutput) {
    inbox.want();
    loop {
        let waiting = match inbox.wait(MOST_INSIDE) {
            Task::Stop => return,
            // The next one can come.
            Task::Take => {
                inbox.want();
                continue;
            }
            Task::Rate(bitrate) => {
                session.set_rate(bitrate);
                continue;
            }
            Task::Give(waiting) => waiting,
        };
        match session.encode(&waiting.picture, waiting.is_key) {
            Ok(Some(made)) => output.encoded(Encoded {
                stamp: waiting.stamp,
                size: setup.size,
                is_key: made.is_key,
                bytes: &made.bytes,
            }),
            Ok(None) => output.dropped(waiting.stamp),
            Err(error) => {
                tracing::warn!(%error, "the encoder of the graphics card failed");
                output.dropped(waiting.stamp);
                inbox.fail(error.to_string());
            }
        }
        inbox.made();
    }
}
