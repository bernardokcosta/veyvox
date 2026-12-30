//! The keychain of a Linux desktop, which GNOME, KDE and others offer over D-Bus.

use std::{collections::HashMap, string::FromUtf8Error};

use secret_service::{Collection, EncryptionType, Item, SecretService};
use tokio::runtime::Handle;
use veyvox_client::Token;

/// The keychain that new things go into.
const USUAL: &str = "default";

#[derive(Debug, thiserror::Error)]
pub(super) enum Error {
    #[error(transparent)]
    Keychain(#[from] secret_service::Error),
    #[error("what is kept there is no session")]
    Unreadable(#[from] FromUtf8Error),
}

/// Asks from a thread that may wait. Connects each time: that is seldom, and the keychain may
/// have been started again in between.
pub(super) struct Sessions(String);

impl Sessions {
    pub(super) const fn new(service: String) -> Self {
        Self(service)
    }

    /// The session at a server, if there is one.
    pub(super) fn read(&self, server: &str) -> Result<Option<Token>, Error> {
        Handle::current().block_on(async {
            let keychain = connect().await?;
            let Some(item) = find(&keychain, self.about(server))
                .await?
                .into_iter()
                .next()
            else {
                return Ok(None);
            };
            let token = String::from_utf8(item.get_secret().await?)?;
            Ok(Some(Token::new(token)))
        })
    }

    /// Keeps the session at a server, or forgets it.
    pub(super) fn keep(&self, server: &str, token: Option<&Token>) -> Result<(), Error> {
        Handle::current().block_on(async {
            let keychain = connect().await?;
            let about = self.about(server);
            if let Some(token) = token {
                let usual = usual(&keychain).await?;
                usual.unlock().await?;
                let (label, secret) = (format!("{}: {server}", self.0), token.reveal().as_bytes());
                usual
                    .create_item(&label, about, secret, true, "text/plain")
                    .await?;
            } else {
                for item in find(&keychain, about).await? {
                    item.delete().await?;
                }
            }
            Ok(())
        })
    }

    fn about<'a>(&'a self, server: &'a str) -> HashMap<&'a str, &'a str> {
        HashMap::from([("service", self.0.as_str()), ("username", server)])
    }
}

async fn connect() -> Result<SecretService<'static>, secret_service::Error> {
    SecretService::connect(EncryptionType::Dh).await
}

/// What is known about a session. The desktop may ask for a password to open it.
async fn find<'a>(
    keychain: &'a SecretService<'_>,
    about: HashMap<&str, &str>,
) -> Result<Vec<Item<'a>>, secret_service::Error> {
    let mut found = keychain.search_items(about).await?;
    if !found.locked.is_empty() {
        let locked: Vec<_> = found.locked.iter().collect();
        keychain.unlock_all(&locked).await?;
    }
    found.unlocked.append(&mut found.locked);
    Ok(found.unlocked)
}

async fn usual<'a>(
    keychain: &'a SecretService<'_>,
) -> Result<Collection<'a>, secret_service::Error> {
    match keychain.get_default_collection().await {
        // Nobody kept anything on this desktop so far.
        Err(secret_service::Error::NoResult) => keychain.create_collection("Default", USUAL).await,
        found => found,
    }
}
