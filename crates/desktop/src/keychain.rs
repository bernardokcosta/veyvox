//! The place where the system keeps passwords.

use std::ffi::OsStr;

use keyring::{Entry, Error};
use tokio::{
    sync::{mpsc, oneshot},
    task,
};
use veyvox_client::{Origin, Token};

const SERVICE: &str = "Veyvox";

/// Where the sessions are kept. Asking the system can take long, even until somebody types
/// a password, so it never happens on the thread of the window.
#[derive(Debug, Clone)]
pub(crate) struct Keychain {
    /// The session that a script goes on with. Then the system is not asked.
    #[cfg(feature = "stage")]
    given: Option<Token>,
    errands: mpsc::UnboundedSender<Errand>,
}

/// Something to do there.
#[derive(Debug)]
enum Errand {
    Read {
        server: String,
        answer: oneshot::Sender<Option<Token>>,
    },
    Keep {
        server: String,
        token: Option<Token>,
    },
}

impl Keychain {
    /// The sessions of the usual folder, or of another. Needs a tokio runtime.
    pub(crate) fn new(folder: Option<&OsStr>) -> Self {
        let service = folder.map_or_else(
            || SERVICE.to_owned(),
            |folder| format!("{SERVICE} {}", folder.display()),
        );
        // Somebody signs in and out by hand: there are never many.
        let (errands, mut waiting) = mpsc::unbounded_channel::<Errand>();
        // One after the other: whoever asks learns what was kept just before.
        task::spawn_blocking(move || {
            while let Some(errand) = waiting.blocking_recv() {
                match errand {
                    // Nobody may wait for it any more.
                    Errand::Read { server, answer } => drop(answer.send(read(&service, &server))),
                    Errand::Keep { server, token } => {
                        if let Err(error) = keep(&service, &server, token.as_ref()) {
                            tracing::error!(%error, "the keychain did not keep the session");
                        }
                    }
                }
            }
        });
        Self {
            #[cfg(feature = "stage")]
            given: None,
            errands,
        }
    }

    #[cfg(feature = "stage")]
    pub(crate) fn with(self, given: Option<Token>) -> Self {
        Self { given, ..self }
    }

    /// The session at a server.
    pub(crate) async fn read(&self, server: &Origin) -> Option<Token> {
        #[cfg(feature = "stage")]
        if self.given.is_some() {
            return self.given.clone();
        }
        let (answer, answered) = oneshot::channel();
        let server = server.to_string();
        if self.errands.send(Errand::Read { server, answer }).is_err() {
            tracing::error!("nobody reads the keychain any more");
        }
        answered.await.ok().flatten()
    }

    /// Keeps the session at a server, or forgets it.
    pub(crate) fn write(&self, server: &Origin, token: Option<Token>) {
        #[cfg(feature = "stage")]
        if self.given.is_some() {
            return;
        }
        let server = server.to_string();
        if self.errands.send(Errand::Keep { server, token }).is_err() {
            tracing::error!("nobody writes into the keychain any more");
        }
    }
}

fn read(service: &str, server: &str) -> Option<Token> {
    match Entry::new(service, server).and_then(|entry| entry.get_password()) {
        Ok(token) => Some(Token::new(token)),
        Err(Error::NoEntry) => None,
        Err(error) => {
            tracing::error!(%error, "the keychain cannot be read");
            None
        }
    }
}

fn keep(service: &str, server: &str, token: Option<&Token>) -> keyring::Result<()> {
    let entry = Entry::new(service, server)?;
    match token {
        Some(token) => entry.set_password(token.reveal()),
        None => match entry.delete_credential() {
            Err(Error::NoEntry) => Ok(()),
            answer => answer,
        },
    }
}
