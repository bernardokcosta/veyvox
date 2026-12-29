//! "Save to stickers" in the menus of pictures.

use std::rc::Rc;

use dioxus::prelude::*;
use veyvox_client::{
    api::Api,
    stickers::{MAX_COLLECTED_MB, NotCollected, Source, collect},
};

use super::name_of;
use crate::{
    account::use_api,
    desk::{Desk, use_desk},
    host::{Host, use_host},
    layers::{Item, action},
    parts::{Toasts, Tone, use_toasts},
    texts::{Texts, use_texts},
};

/// The outline of a tile with a plus in it.
const KEEP: &str = "M8 2.15h8A5.85 5.85 0 0 1 21.85 8v8A5.85 5.85 0 0 1 16 21.85H8A5.85 5.85 0 0 1 2.15 16V8A5.85 5.85 0 0 1 8 2.15zM8 3.85A4.15 4.15 0 0 0 3.85 8v8A4.15 4.15 0 0 0 8 20.15h8A4.15 4.15 0 0 0 20.15 16V8A4.15 4.15 0 0 0 16 3.85zM11.15 7h1.7v4.15H17v1.7h-4.15V17h-1.7v-4.15H7v-1.7h4.15z";

/// Keeps pictures that somebody sees as stickers of their own.
#[derive(Clone)]
pub(crate) struct Collector {
    api: Signal<Option<Api>>,
    desk: Desk,
    host: Rc<dyn Host>,
    toasts: Toasts,
    texts: Texts,
}

pub(crate) fn use_collector() -> Collector {
    Collector {
        api: use_api(),
        desk: use_desk(),
        host: use_host(),
        toasts: use_toasts(),
        texts: use_texts(),
    }
}

impl Collector {
    /// The line for a sticker at this address.
    pub(crate) fn of_sticker(&self, address: &str) -> Option<Item> {
        let name = self.texts.get("chat:stickers.sticker");
        self.item(&format!("sticker:{address}"), name)
    }

    /// The line for a picture somebody uploaded, by the name of its file.
    pub(crate) fn of_upload(&self, address: &str, file_name: &str) -> Option<Item> {
        let name = match name_of(file_name) {
            name if name.trim().is_empty() => self.texts.get("chat:stickers.sticker"),
            name => name,
        };
        self.item(address, name)
    }

    fn item(&self, picture: &str, name: String) -> Option<Item> {
        let source = {
            let api = self.api.peek();
            Source::of(picture, api.as_ref()?.origin())?
        };
        let collector = self.clone();
        let label = self.texts.get("chat:stickers.save");
        Some(action(label, KEEP, move || {
            collector.keep(source.clone(), name.clone());
        }))
    }

    fn keep(&self, source: Source, name: String) {
        let Some(api) = self.api.peek().clone() else {
            return;
        };
        let (toasts, texts) = (self.toasts, self.texts);
        let outside = self.host.outside_http();
        toasts.show(Tone::Info, texts.get("chat:stickers.uploading"));
        self.desk.spawn(async move {
            match collect(&api, &outside, &source, &name).await {
                Ok(()) => toasts.show(Tone::Success, texts.get("chat:stickers.saved")),
                Err(reason) => toasts.warn(why(&reason, texts)),
            }
        });
    }
}

fn why(reason: &NotCollected, texts: Texts) -> String {
    match reason {
        NotCollected::Asked(failure) => texts.failure(failure),
        NotCollected::Gone => texts.get("chat:stickers.downloadFailed"),
        NotCollected::Size => {
            texts.fill("chat:stickers.invalidSize", &[("max", &MAX_COLLECTED_MB)])
        }
    }
}
