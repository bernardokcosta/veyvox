//! The apps of before 1.19 have no page of their own: they show that of their server, which is
//! this one now. Here they are helped to the app that takes their place. The one for computers
//! loads and installs it itself wherever that works; `start.js` finds out which one it is.

use serde::Deserialize;
use tokio::sync::watch;
use veyvox_ui::{UpdateState, UpdateWay};
use wasm_bindgen::{JsCast as _, JsValue, closure::Closure, prelude::wasm_bindgen};
use web_sys::{
    Document, Window,
    js_sys::{JSON, Promise, Reflect},
};

use super::{begin, done};

#[wasm_bindgen]
extern "C" {
    /// What the app for computers offers to a page, see `preload.ts` of 1.18.
    #[derive(Clone)]
    pub(super) type Bridge;
    #[wasm_bindgen(method, catch, js_name = getUpdateStatus)]
    fn update_status(this: &Bridge) -> Result<Promise, JsValue>;
    #[wasm_bindgen(method, catch, js_name = onUpdateStatusChanged)]
    fn on_update_status(this: &Bridge, hear: &Closure<dyn FnMut(JsValue)>) -> Result<(), JsValue>;
    #[wasm_bindgen(method, catch, js_name = checkForUpdates)]
    fn check_for_updates(this: &Bridge) -> Result<(), JsValue>;
    #[wasm_bindgen(method, catch, js_name = installUpdate)]
    fn install_update(this: &Bridge) -> Result<(), JsValue>;
}

/// The old app that shows this page.
pub(super) enum OldApp {
    Desktop(Bridge),
    /// It knows nothing of updates.
    Android,
}

impl OldApp {
    pub(super) fn of(window: &Window, document: &Document) -> Option<Self> {
        let which = document.document_element()?.get_attribute("data-old-app")?;
        if which != "desktop" {
            return Some(Self::Android);
        }
        let bridge = Reflect::get(window, &"veyvox".into()).ok()?;
        Some(Self::Desktop(bridge.unchecked_into()))
    }

    /// Follows what the app says of its update.
    pub(super) fn follow(&self, own_version: String, updates: &watch::Sender<UpdateState>) {
        let Self::Desktop(bridge) = self else {
            updates.send_replace(UpdateState::Available {
                version: own_version,
            });
            return;
        };
        let changed = updates.clone();
        let hear = Closure::<dyn FnMut(JsValue)>::new(move |news: JsValue| tell(&changed, &news));
        let (bridge, updates) = (bridge.clone(), updates.clone());
        begin(async move {
            let known = async {
                bridge.on_update_status(&hear)?;
                hear.forget();
                done(bridge.update_status()?).await
            };
            match known.await {
                Ok(news) => tell(&updates, &news),
                Err(error) => tracing::warn!(?error, "the old app says nothing of its update"),
            }
        });
    }

    pub(super) const fn way(&self) -> UpdateWay {
        match self {
            // What it cannot install, it calls available and never ready.
            Self::Desktop(_) => UpdateWay::Own,
            Self::Android => UpdateWay::ByHand,
        }
    }

    pub(super) fn check(&self) {
        if let Self::Desktop(bridge) = self {
            let _ = bridge.check_for_updates();
        }
    }

    pub(super) fn install(&self) {
        if let Self::Desktop(bridge) = self {
            let _ = bridge.install_update();
        }
    }
}

fn tell(updates: &watch::Sender<UpdateState>, news: &JsValue) {
    let words = JSON::stringify(news).ok().map(String::from);
    let snapshot = words.and_then(|words| serde_json::from_str::<Snapshot>(&words).ok());
    if let Some(snapshot) = snapshot {
        updates.send_replace(snapshot.state());
    }
}

/// How the app for computers says it.
#[derive(Deserialize)]
struct Snapshot {
    capability: Capability,
    status: Status,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Capability {
    Auto,
    Manual,
    External,
}

#[derive(Deserialize)]
#[serde(tag = "phase", rename_all = "kebab-case")]
enum Status {
    Idle,
    Checking,
    Available {
        version: String,
    },
    #[serde(rename_all = "camelCase")]
    Downloading {
        version: String,
        percent: f64,
        bytes_per_second: f64,
    },
    Ready {
        version: String,
    },
    Failed {
        version: Option<String>,
    },
    UpToDate,
}

impl Snapshot {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "both are cut to what fits"
    )]
    fn state(self) -> UpdateState {
        match self.status {
            // Whatever installed it takes care of that.
            _ if self.capability == Capability::External => UpdateState::Unknown,
            Status::Idle => UpdateState::Unknown,
            Status::Checking => UpdateState::Checking,
            Status::Ready { version } if self.capability == Capability::Auto => {
                UpdateState::Ready { version }
            }
            Status::Available { version } | Status::Ready { version } => {
                UpdateState::Available { version }
            }
            Status::Downloading {
                version,
                percent,
                bytes_per_second,
            } => UpdateState::Loading {
                version,
                percent: percent.clamp(0.0, 100.0) as u8,
                bytes_per_second: bytes_per_second as u64,
            },
            Status::Failed { version } => UpdateState::Failed { version },
            Status::UpToDate => UpdateState::Newest,
        }
    }
}
