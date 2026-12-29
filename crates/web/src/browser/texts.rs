//! The texts, which a page loads only in the language of whoever reads it.

use std::{cell::OnceCell, time::Duration};

use futures_util::future::try_join;
use veyvox_client::time::sleep;
use veyvox_locale::{Catalog, Language};
use veyvox_ui::{Host, Settings};
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{Response, Window};

use super::done;

/// How long until files that did not come are asked for again.
const RETRY: Duration = Duration::from_secs(2);

/// The address of one of the files that belong to this version of the page.
pub(crate) fn asset(window: &Window, name: &str) -> String {
    let place = window
        .document()
        .and_then(|document| document.document_element())
        .and_then(|root| root.get_attribute("data-assets"))
        .unwrap_or_default();
    format!("{place}/{name}")
}

/// What was loaded.
#[derive(Default)]
pub(super) struct Texts {
    english: OnceCell<String>,
    first: OnceCell<(Language, String)>,
}

impl Texts {
    /// Loads the language to show, however long that takes: without it there is nothing to
    /// show.
    pub(super) async fn begin(&self, window: &Window, host: &dyn Host) {
        let language = Settings::load(host).language(host);
        loop {
            let both = try_join(load(window, Language::En), load(window, language)).await;
            match both {
                Ok((english, own)) if Catalog::read(language, &own, &english).is_ok() => {
                    let _ = self.english.set(english);
                    let _ = self.first.set((language, own));
                    return;
                }
                Ok(_) => tracing::error!(?language, "the texts are no texts"),
                Err(error) => tracing::warn!(?error, ?language, "the texts did not come"),
            }
            sleep(RETRY).await;
        }
    }

    /// The language that was loaded at the start.
    pub(super) fn first(&self) -> Catalog {
        let catalog = self.first.get().zip(self.english.get());
        let read = catalog
            .and_then(|((language, own), english)| Catalog::read(*language, own, english).ok());
        match read {
            Some(catalog) => catalog,
            None => unreachable!("the page is opened with its texts"),
        }
    }

    pub(super) fn english(&self) -> String {
        self.english.get().cloned().unwrap_or_default()
    }
}

/// Another language. `english` is for what it lacks.
pub(super) async fn read(window: &Window, language: Language, english: String) -> Option<Catalog> {
    let own = load(window, language).await;
    let own = own
        .inspect_err(|error| tracing::warn!(?error, ?language, "the texts did not come"))
        .ok()?;
    Catalog::read(language, &own, &english).ok()
}

async fn load(window: &Window, language: Language) -> Result<String, JsValue> {
    let address = asset(window, &format!("texts/{}.json", language.code()));
    let answer: Response = done(window.fetch_with_str(&address)).await?.dyn_into()?;
    if !answer.ok() {
        return Err(answer.status().into());
    }
    let text = done(answer.text()?).await?;
    text.as_string().ok_or(JsValue::NULL)
}
