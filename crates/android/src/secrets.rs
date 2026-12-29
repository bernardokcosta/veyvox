//! The sessions, in the part of the phone that keeps keys.

use tokio::{
    sync::{mpsc, oneshot},
    task,
};
use veyvox_client::{Origin, Token};
use veyvox_java::{Question, bridge};

/// Under this name is the server that somebody used last. Its session is kept under the address.
pub(crate) const SERVER: &str = "server";

/// Asking the phone can take a while, so it never happens on the thread that draws.
#[derive(Debug, Clone)]
pub(crate) struct Secrets(mpsc::UnboundedSender<Errand>);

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

/// Whoever has no page to ask needs it, see [`crate::closed`].
fn remember(server: Option<&str>) {
    bridge::order(&Question::KeepSecret {
        name: SERVER,
        secret: server,
    });
}

/// Keeps a session, or takes it away.
pub(crate) fn keep(server: &str, token: Option<&Token>) {
    remember(token.map(|_| server));
    bridge::order(&Question::KeepSecret {
        name: server,
        secret: token.map(Token::reveal),
    });
}

impl Secrets {
    /// Needs a tokio runtime.
    pub(crate) fn new() -> Self {
        // Somebody signs in and out by hand: there are never many.
        let (errands, mut waiting) = mpsc::unbounded_channel::<Errand>();
        // One after the other: whoever asks learns what was kept just before.
        task::spawn_blocking(move || {
            while let Some(errand) = waiting.blocking_recv() {
                match errand {
                    Errand::Read { server, answer } => {
                        remember(Some(&server));
                        let secret = bridge::ask::<Option<String>>(&Question::Secret {
                            name: &server,
                        });
                        // Nobody may wait for it any more.
                        let _ = answer.send(secret.flatten().map(Token::new));
                    }
                    Errand::Keep { server, token } => keep(&server, token.as_ref()),
                }
            }
        });
        Self(errands)
    }

    pub(crate) async fn read(self, server: Origin) -> Option<Token> {
        let (answer, answered) = oneshot::channel();
        let server = server.to_string();
        self.0.send(Errand::Read { server, answer }).ok()?;
        answered.await.ok()?
    }

    pub(crate) fn keep(&self, server: &Origin, token: Option<Token>) {
        let server = server.to_string();
        if self.0.send(Errand::Keep { server, token }).is_err() {
            tracing::error!("nobody keeps the session");
        }
    }
}
