//! What this device keeps for one account at one server.

use std::rc::Rc;

use dioxus::prelude::*;
use serde::{Serialize, de::DeserializeOwned};
use veyvox_client::Origin;
use veyvox_domain::ids::UserId;

use crate::{
    host::{Host, use_host},
    settings::{load, save},
};

/// Keeps things apart from those of other accounts, whose ids can be the same at another
/// server.
#[derive(Clone)]
pub(crate) struct Own {
    host: Rc<dyn Host>,
    account: Rc<str>,
}

impl Own {
    fn new(host: Rc<dyn Host>, server: &Origin, user: UserId) -> Self {
        Self {
            host,
            account: account(server, user).into(),
        }
    }

    pub(crate) fn load<T: DeserializeOwned>(&self, name: &str) -> Option<T> {
        load(&*self.host, &self.named(name))
    }

    /// The same, or what the whole device has under another name.
    pub(crate) fn load_or<T: DeserializeOwned>(&self, name: &str, of_device: &str) -> Option<T> {
        self.load(name).or_else(|| load(&*self.host, of_device))
    }

    pub(crate) fn save<T: Serialize>(&self, name: &str, value: &T) {
        save(&*self.host, &self.named(name), value);
    }

    /// A name that no other account has.
    pub(crate) fn named(&self, name: &str) -> String {
        format!("{name}-{}", self.account)
    }
}

/// The name of something that is kept for an account.
pub(crate) fn named(name: &str, server: &Origin, user: UserId) -> String {
    format!("{name}-{}", account(server, user))
}

/// A name for a file. Letters that a disk could take as something else are written as numbers.
fn account(server: &Origin, user: UserId) -> String {
    let mut name = String::new();
    for letter in server.to_string().chars() {
        if letter.is_ascii_lowercase() || letter.is_ascii_digit() || letter == '.' {
            name.push(letter);
        } else {
            name.extend(format!("_{:x}", u32::from(letter)).chars());
        }
    }
    format!("{name}-{user}")
}

/// Makes a place for what is kept for this account, for everything below.
pub(crate) fn use_own_provider(server: &Origin, user: UserId) -> Own {
    let host = use_host();
    use_context_provider(|| Own::new(host, server, user))
}

pub(crate) fn use_own() -> Own {
    use_context()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn no_two_accounts_share_a_name() {
        let servers = [
            "https://example.com",
            "http://example.com",
            "https://example.com:8443",
            "https://example.com8443",
        ];
        let names: BTreeSet<_> = servers
            .iter()
            .flat_map(|server| {
                let server: Origin = server.parse().unwrap();
                [1, 11].map(|user| account(&server, UserId::new(user)))
            })
            .collect();
        assert_eq!(names.len(), servers.len() * 2);
    }

    #[test]
    fn a_name_is_one_that_every_disk_takes() {
        let server: Origin = "http://[::1]:3000".parse().unwrap();
        let name = account(&server, UserId::new(7));
        let is_plain = |letter: char| letter.is_ascii_alphanumeric() || "._-".contains(letter);
        assert!(name.chars().all(is_plain), "{name}");
    }
}
