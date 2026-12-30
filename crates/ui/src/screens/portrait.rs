//! The picture somebody can choose while they sign up.

use dioxus::prelude::*;
use veyvox_client::{
    Token,
    api::Api,
    files::{Content, NotMoved, Outbound, upload_picture},
};
use veyvox_protocol::{ChangeAccount, Patch};

use crate::{
    host::{Wanted, use_host},
    parts::{Avatar, Crop, Drawn, shapes::PHOTO_CAMERA},
    texts::use_texts,
};

/// How many pixels it has on each side.
const SIDE: u32 = 256;
const NAME: &str = "avatar.webp";

/// A picture that waits for its account.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Portrait {
    bytes: Vec<u8>,
    /// Where it can be looked at until then.
    address: Option<String>,
}

impl Portrait {
    /// Gives it to the account, which is there without it too.
    pub(super) async fn give(self, api: &Api, token: Token) {
        let api = api.signed_in(token);
        let given = async {
            let name = upload_picture(&api, NAME, self.bytes).await?;
            let change = ChangeAccount {
                avatar: Patch::Set(name),
                ..ChangeAccount::default()
            };
            api.change_account(&change).await.map_err(NotMoved::Asked)
        };
        if let Err(failure) = given.await {
            tracing::warn!(%failure, "a new account has no picture yet");
        }
    }
}

/// How somebody will look, with a click to choose a picture.
#[component]
pub(super) fn PortraitChoice(
    portrait: Signal<Option<Portrait>>,
    name: String,
    color: String,
) -> Element {
    let texts = use_texts();
    let host = use_host();
    let mut portrait = portrait;
    let mut chosen = use_signal(|| None::<Outbound>);
    let opener = host.clone();
    let choose = use_callback(move |()| {
        let file = opener.choose_file(Wanted::Picture);
        spawn(async move {
            if let Some(file) = file.await {
                chosen.set(Some(file));
            }
        });
    });
    let cut = move |bytes: Vec<u8>| {
        let host = host.clone();
        spawn(async move {
            let file = Outbound {
                name: NAME.to_owned(),
                size: bytes.len() as u64,
                content: Content::Bytes(bytes.clone().into()),
            };
            let address = host.open_picture(&file).await.map(|shown| shown.address);
            portrait.set(Some(Portrait { bytes, address }));
        });
    };
    let picture = portrait.read().as_ref().and_then(|it| it.address.clone());
    rsx! {
        div { class: "flex flex-col items-center mb-5",
            button {
                r#type: "button",
                class: "relative group",
                "aria-label": texts.get("auth:register.uploadPhoto"),
                onclick: move |_| choose.call(()),
                Avatar {
                    picture,
                    name,
                    id: "",
                    color,
                    size: 80,
                }
                div { class: "absolute inset-0 rounded-full bg-black/40 opacity-0 group-hover:opacity-100 transition-opacity flex items-center justify-center",
                    Drawn { shape: PHOTO_CAMERA, size: 24, class: "text-white" }
                }
            }
            button {
                r#type: "button",
                class: "text-xs text-accent-primary hover:underline mt-2",
                onclick: move |_| choose.call(()),
                {texts.get("auth:register.uploadPhoto")}
            }
        }
        if let Some(file) = chosen() {
            Crop {
                file,
                title: texts.get("auth:register.cropAvatarTitle"),
                is_round: true,
                most: SIDE,
                ondone: cut,
                onclose: move |()| chosen.set(None),
            }
        }
    }
}
