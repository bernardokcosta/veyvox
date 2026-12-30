use dioxus::prelude::*;
use veyvox_client::{
    Origin,
    api::{Api, Failure},
};

use super::field::{Card, Field, Heading, MainButton};
use crate::{
    app::{Stage, enter_server, use_stage},
    host::use_host,
    parts::Problem,
    settings::{Settings, use_settings},
    texts::{Texts, use_texts},
};

/// Asks for the address of a server, and goes there if there is one.
#[component]
pub(crate) fn ChooseServer(instead_of: Option<Api>) -> Element {
    let host = use_host();
    let texts = use_texts();
    let settings = use_settings();
    let mut stage = use_stage();
    let address = use_signal(|| {
        let known = instead_of.as_ref().map(|api| api.origin().to_string());
        known.unwrap_or_default()
    });
    let mut problem = use_signal(|| None::<String>);
    // An address of which somebody read that everything can be read on the way there.
    let mut warned = use_signal(|| None::<String>);
    let is_warned = use_memo(move || warned.read().as_ref() == Some(&*address.read()));
    let mut is_busy = use_signal(|| false);

    let connect = {
        let host = host.clone();
        use_callback(move |()| {
            if is_busy() {
                return;
            }
            problem.set(None);
            let is_exposed = address
                .peek()
                .parse()
                .is_ok_and(|it: Origin| it.is_exposed());
            if is_exposed && !*is_warned.peek() {
                warned.set(Some(address()));
                return;
            }
            let host = host.clone();
            let http = host.http();
            spawn(async move {
                is_busy.set(true);
                // Whoever is found is written into the settings, so nobody may be reading them.
                let known = settings.peek().clone();
                match find_server(http, &address(), &known).await {
                    Ok(api) => {
                        enter_server(&*host, settings, &api);
                        let token = host.token(api.origin()).await;
                        stage.set(match token {
                            Some(token) => Stage::Inside(api, token),
                            None => Stage::SignedOut(api),
                        });
                    }
                    Err(why) => problem.set(Some(why.text(texts))),
                }
                is_busy.set(false);
            });
        })
    };
    let go_back = move |api: Api| {
        let host = host.clone();
        spawn(async move {
            let token = host.token(api.origin()).await;
            stage.set(match token {
                Some(token) => Stage::Inside(api, token),
                None => Stage::SignedOut(api),
            });
        });
    };

    let connect_text = match (is_busy(), is_warned()) {
        (true, _) => "native:server.connecting",
        (false, true) => "native:server.insecureConnect",
        (false, false) => "native:server.connect",
    };
    let (title, subtitle) = if instead_of.is_some() {
        ("native:server.switchTitle", "native:server.switchSubtitle")
    } else {
        (
            "native:server.welcomeTitle",
            "native:server.welcomeSubtitle",
        )
    };
    rsx! {
        Card {
            Heading { title: texts.get(title), subtitle: texts.get(subtitle) }
            if let Some(problem) = problem() {
                Problem { text: problem }
            } else if is_warned() {
                Problem { text: texts.get("native:server.insecure") }
            }
            Field {
                label: texts.get("native:server.urlLabel"),
                text: address,
                is_needed: false,
                is_first: true,
                placeholder: "chat.example.com",
                onenter: connect,
            }
            MainButton {
                text: texts.get(connect_text),
                is_off: is_busy(),
                onclick: connect,
            }
            if let Some(api) = instead_of {
                button {
                    r#type: "button",
                    class: "w-full mt-2 py-2.5 text-sm text-txt-secondary hover:text-txt-primary hover:bg-interactive-hover font-medium rounded border border-tint/[0.06] transition-colors",
                    onclick: move |_| go_back(api.clone()),
                    {texts.get("native:server.cancel")}
                }
            }
        }
    }
}

/// Why somebody cannot go there.
#[derive(Debug, Clone, PartialEq, Eq)]
enum NoServer {
    Empty,
    /// Something else is there, or nothing that could be an address was written.
    NotVeyvox,
    Unreachable,
    Status(u16),
}

impl NoServer {
    fn text(&self, texts: Texts) -> String {
        match self {
            Self::Empty => texts.get("native:server.errorEmpty"),
            Self::NotVeyvox => texts.get("native:server.errorNotVeyvox"),
            Self::Unreachable => texts.get("native:server.errorUnreachable"),
            Self::Status(status) => texts.fill("native:server.errorStatus", &[("status", status)]),
        }
    }
}

impl From<Failure> for NoServer {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Refused(refusal) if refusal.status == 404 => Self::NotVeyvox,
            Failure::Refused(refusal) => Self::Status(refusal.status),
            Failure::Unreachable => Self::Unreachable,
            Failure::Unreadable => Self::NotVeyvox,
        }
    }
}

async fn find_server(
    http: reqwest::Client,
    address: &str,
    settings: &Settings,
) -> Result<Api, NoServer> {
    if address.trim().is_empty() {
        return Err(NoServer::Empty);
    }
    let origin: Origin = address.parse().map_err(|_| NoServer::NotVeyvox)?;
    let api = settings.server(Api::new(http, origin));
    api.instance_info().await?;
    Ok(api)
}
