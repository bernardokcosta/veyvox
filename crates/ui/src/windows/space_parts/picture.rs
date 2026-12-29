//! Choosing a picture, cutting out a part of it, and bringing that to the server.

use dioxus::prelude::*;
use veyvox_client::files::{Content, Outbound, upload};

use crate::{
    account::{Account, use_api},
    host::{Wanted, now_ms, use_host},
    parts::Crop,
};

/// The longest side of a picture that is shown small.
pub(crate) const PICTURE_SIDE: u32 = 256;

/// Where a picture is on its way.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Chooser {
    chosen: Signal<Option<Outbound>>,
    is_busy: Signal<bool>,
    api: Account,
    choose: Callback<()>,
}

pub(crate) fn use_chooser() -> Chooser {
    let host = use_host();
    let mut chosen = use_signal(|| None);
    let choose = use_callback(move |()| {
        let file = host.choose_file(Wanted::Picture);
        spawn(async move {
            if let Some(file) = file.await {
                chosen.set(Some(file));
            }
        });
    });
    Chooser {
        chosen,
        is_busy: use_signal(|| false),
        api: use_api(),
        choose,
    }
}

impl Chooser {
    /// Asks for a file on this device.
    pub(crate) fn choose(self) {
        self.choose.call(());
    }

    /// Whether the picture is on its way to the server.
    pub(crate) fn is_busy(self) -> bool {
        (self.is_busy)()
    }

    async fn send(mut self, picture: Vec<u8>) -> Option<String> {
        let api = self.api.peek().clone()?;
        let file = Outbound {
            name: "picture.webp".to_owned(),
            size: picture.len() as u64,
            content: Content::Bytes(picture.into()),
        };
        self.is_busy.set(true);
        let answer = upload(&api, &file, None, now_ms(), |_| {}).await;
        self.is_busy.set(false);
        answer.ok().map(|it| it.filename)
    }
}

/// Where a part of the chosen picture is cut out. Shown only while there is one.
#[component]
pub(crate) fn Cut(
    chooser: Chooser,
    title: String,
    #[props(default = 1.0)] aspect: f64,
    #[props(default)] is_round: bool,
    #[props(default = PICTURE_SIDE)] most: u32,
    /// What the server calls it, or `None` if it did not get there.
    ondone: Callback<Option<String>>,
) -> Element {
    let mut chosen = chooser.chosen;
    let send = use_callback(move |picture: Vec<u8>| {
        spawn(async move {
            let name = chooser.send(picture).await;
            ondone.call(name);
        });
    });
    let Some(file) = chosen() else {
        return rsx! {};
    };
    rsx! {
        Crop {
            file,
            title,
            aspect,
            is_round,
            most,
            ondone: send,
            onclose: move |()| chosen.set(None),
        }
    }
}
