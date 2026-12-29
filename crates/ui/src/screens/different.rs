use dioxus::prelude::*;
use veyvox_client::api::Api;

use super::field::{Card, Heading, MainButton};
use crate::{
    app::{Stage, use_stage},
    host::use_host,
    texts::use_texts,
};

/// The server and this version cannot talk to each other.
#[component]
pub(crate) fn TooDifferent(api: Api) -> Element {
    let texts = use_texts();
    let mut stage = use_stage();
    let host = use_host();
    // The server itself gives a page, so a page that is too old only has to be loaded again.
    let is_page = host.only_server().is_some();
    let label = if is_page {
        "native:recovery.reload"
    } else {
        "auth:login.changeInstance"
    };
    rsx! {
        Card {
            Heading {
                title: texts.get("native:server.tooDifferentTitle"),
                subtitle: texts.get("native:server.tooDifferent"),
            }
            MainButton {
                text: texts.get(label),
                is_off: false,
                onclick: move |()| {
                    if is_page {
                        host.install_update();
                    } else {
                        stage.set(Stage::ChooseServer { instead_of: Some(api.clone()) });
                    }
                },
            }
        }
    }
}
