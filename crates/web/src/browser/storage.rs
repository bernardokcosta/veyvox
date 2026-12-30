//! What the browser keeps for the next time.

use std::collections::BTreeMap;

use veyvox_client::{Origin, Token, reports::CRASHED_AT};
use veyvox_ui::{Adopted, Device, adopt, is_new};
use web_sys::Window;

/// What comes before the name of everything that is kept.
const OWN: &str = "veyvox:";
/// The page before this one had it under the same name, so nobody has to sign in again when
/// the page changes.
const TOKEN: &str = "veyvox_token";

/// Keeps where the page failed, until it is open again.
pub(crate) fn keep_crash(place: &str) {
    if let Some(window) = web_sys::window() {
        Storage::of(&window).write(CRASHED_AT, &format!("\"{place}\""));
    }
}

/// `localStorage`, if the browser lets the page have any.
pub(super) struct Storage(Option<web_sys::Storage>);

impl Storage {
    pub(super) fn of(window: &Window) -> Self {
        let storage = window.local_storage().ok().flatten();
        if storage.is_none() {
            tracing::warn!("this browser keeps nothing for the next time");
        }
        Self(storage)
    }

    fn get(&self, name: &str) -> Option<String> {
        self.0.as_ref()?.get_item(name).ok()?
    }

    fn all(&self) -> BTreeMap<String, String> {
        let storage = self.0.iter();
        let names = storage.flat_map(|storage| {
            let count = storage.length().unwrap_or(0);
            (0..count).filter_map(|at| storage.key(at).ok()?)
        });
        names
            .filter_map(|name| Some((self.get(&name)?, name)))
            .map(|(value, name)| (name, value))
            .collect()
    }

    fn set(&self, name: &str, text: Option<&str>) {
        let Some(storage) = &self.0 else {
            return;
        };
        let done = match text {
            Some(text) => storage.set_item(name, text),
            None => storage.remove_item(name),
        };
        if done.is_err() {
            // There is a limit. What was kept before stays.
            tracing::warn!("there is no place to keep something");
        }
    }

    pub(super) fn read(&self, name: &str) -> Option<String> {
        self.get(&format!("{OWN}{name}"))
    }

    pub(super) fn write(&self, name: &str, text: &str) {
        self.set(&format!("{OWN}{name}"), Some(text));
    }

    pub(super) fn token(&self) -> Option<Token> {
        let token = self.get(TOKEN)?;
        (!token.is_empty()).then(|| Token::new(token))
    }

    pub(super) fn keep_token(&self, token: Option<&Token>) {
        self.set(TOKEN, token.map(Token::reveal));
    }

    /// Takes over what the page before this one kept. That stays as it is.
    pub(super) fn adopt(&self, server: &Origin) {
        if !is_new(|name| self.read(name)) {
            return;
        }
        let Adopted { texts, .. } = adopt(server, &self.all(), None, Device::Same);
        for (name, text) in texts {
            self.write(&name, &text);
        }
    }
}
