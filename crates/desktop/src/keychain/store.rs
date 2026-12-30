//! The keychain of Windows and macOS.

use std::sync::Arc;

#[cfg(target_os = "macos")]
use apple_native_keyring_store::keychain::Store;
use keyring_core::{CredentialStore, Entry, Error, Result};
use veyvox_client::Token;
#[cfg(windows)]
use windows_native_keyring_store::Store;

pub(super) struct Sessions {
    service: String,
    store: Option<Arc<CredentialStore>>,
}

impl Sessions {
    pub(super) const fn new(service: String) -> Self {
        Self {
            service,
            store: None,
        }
    }

    /// The session at a server, if there is one.
    pub(super) fn read(&mut self, server: &str) -> Result<Option<Token>> {
        match self.entry(server)?.get_password() {
            Ok(token) => Ok(Some(Token::new(token))),
            Err(Error::NoEntry) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Keeps the session at a server, or forgets it.
    pub(super) fn keep(&mut self, server: &str, token: Option<&Token>) -> Result<()> {
        let entry = self.entry(server)?;
        match token {
            Some(token) => entry.set_password(token.reveal()),
            None => match entry.delete_credential() {
                Err(Error::NoEntry) => Ok(()),
                answer => answer,
            },
        }
    }

    fn entry(&mut self, server: &str) -> Result<Entry> {
        let store = match &self.store {
            Some(store) => store,
            None => self.store.insert(Store::new()?),
        };
        Entry::new_in_store(store, &self.service, server)
    }
}
