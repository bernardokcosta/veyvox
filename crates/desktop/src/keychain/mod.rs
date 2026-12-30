//! The place where the system keeps passwords.

#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(not(target_os = "linux"), path = "store.rs")]
mod sessions;

use std::ffi::OsStr;

use tokio::{
    sync::{mpsc, oneshot},
    task,
};
use veyvox_client::{Origin, Token};

use sessions::Sessions;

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
            let mut sessions = Sessions::new(service);
            while let Some(errand) = waiting.blocking_recv() {
                match errand {
                    // Nobody may wait for it any more.
                    Errand::Read { server, answer } => {
                        drop(answer.send(read(&mut sessions, &server)));
                    }
                    Errand::Keep { server, token } => {
                        if let Err(error) = sessions.keep(&server, token.as_ref()) {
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

fn read(sessions: &mut Sessions, server: &str) -> Option<Token> {
    let token = sessions.read(server);
    token.unwrap_or_else(|error| {
        tracing::error!(%error, "the keychain cannot be read");
        None
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "writes into the keychain of this computer"]
    async fn a_session_is_kept_until_somebody_signs_out() {
        let keychain = Keychain::new(Some(OsStr::new("of a test")));
        let server: Origin = "https://keychain.example.com".parse().unwrap();
        assert!(keychain.read(&server).await.is_none());

        keychain.write(&server, Some(Token::new("a session".to_owned())));
        let kept = keychain.read(&server).await;
        keychain.write(&server, None);

        assert_eq!(kept.unwrap().reveal(), "a session");
        assert!(keychain.read(&server).await.is_none());
    }
}
