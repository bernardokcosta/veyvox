//! Asking to be told, and what happens when that works.

use std::time::Duration;

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::{sync::mpsc, task, time::timeout};
use veyvox_client::api::PushAddress;
use veyvox_java::{Question, Told as OfJava, bridge};
use veyvox_ui::{About, Push, PushWords, Wait, Which};

use super::{
    sealed::{Keys, encode},
    told::{Told, read},
};
use crate::notices;

/// Secrets are kept under these names.
const KEPT: &str = "push";
const WORDS: &str = "push-words";
/// The app that delivers may have to connect first.
const PATIENCE: Duration = Duration::from_secs(15);
/// Answers that nobody waits for.
const ANSWERS: usize = 8;

/// What this phone asked for.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Kept {
    /// Names it between this app and the one that delivers. Nobody else can guess it.
    token: String,
    /// The app that delivers.
    through: String,
    /// The key of the server, as it is handed over.
    server: String,
    keys: Keys,
}

impl Kept {
    fn load() -> Option<Self> {
        load(KEPT)
    }

    fn new(through: String, server: String) -> Self {
        Self {
            token: encode(&rand::random::<[u8; 32]>()),
            through,
            server,
            keys: Keys::generate(),
        }
    }

    /// Asks no more. The app that delivers forgets it, if it is still there.
    fn end(&self) {
        bridge::order(&Question::PushEnd {
            through: &self.through,
            token: &self.token,
        });
    }
}

fn load<T: DeserializeOwned>(name: &str) -> Option<T> {
    let kept = bridge::ask::<Option<String>>(&Question::Secret { name })??;
    serde_json::from_str(&kept).ok()
}

fn save<T: Serialize>(name: &str, value: Option<&T>) {
    let secret = value.and_then(|value| serde_json::to_string(value).ok());
    bridge::order(&Question::KeepSecret {
        name,
        secret: secret.as_deref(),
    });
}

/// Asks to be told.
pub(crate) struct Subscriber;

impl Push for Subscriber {
    fn subscribe(&self, key: Vec<u8>) -> Wait<Option<PushAddress>> {
        Box::pin(async move {
            let server = encode(&key);
            let kept = task::spawn_blocking(move || prepare(server)).await.ok()??;
            let address = ask(&kept).await;
            if address.is_none() {
                // Whoever was refused has to come with another name the next time.
                let _ = task::spawn_blocking(move || {
                    kept.end();
                    save::<Kept>(KEPT, None);
                })
                .await;
            }
            address
        })
    }

    fn unsubscribe(&self) -> Wait<()> {
        Box::pin(async {
            let _ = task::spawn_blocking(|| {
                if let Some(kept) = Kept::load() {
                    kept.end();
                    save::<Kept>(KEPT, None);
                }
                let all: Which = std::rc::Rc::new(|_: About| true);
                notices::withdraw(&all);
            })
            .await;
        })
    }

    fn keep_words(&self, words: PushWords) {
        task::spawn_blocking(move || save(WORDS, Some(&words)));
    }

    fn changed(&self) -> Wait<()> {
        Box::pin(async {
            let (say, mut said) = mpsc::channel(1);
            let _listening = bridge::listen(move |told| {
                if matches!(told, OfJava::PushOver { .. }) {
                    // One is enough.
                    let _ = say.try_send(());
                }
            });
            said.recv().await;
        })
    }
}

/// What to ask for, and by way of which app. `None` if there is none that delivers.
fn prepare(server: String) -> Option<Kept> {
    let before = Kept::load();
    let through = bridge::ask::<Option<String>>(&Question::PushThrough {
        last: before.as_ref().map(|it| it.through.as_str()),
    })??;
    if let Some(before) = before {
        if before.through == through && before.server == server {
            return Some(before);
        }
        before.end();
    }
    let kept = Kept::new(through, server);
    save(KEPT, Some(&kept));
    Some(kept)
}

/// Asks the app that delivers, which gives the same address again for as long as it is good.
async fn ask(kept: &Kept) -> Option<PushAddress> {
    let keys = kept.keys.shared()?;
    let (say, mut said) = mpsc::channel(ANSWERS);
    let token = kept.token.clone();
    let _listening = bridge::listen(move |told| {
        let answer = match told {
            OfJava::PushAddress { token: of, address } if *of == token => Some(address.clone()),
            OfJava::PushOver { token: of } if *of == token => None,
            _ => return,
        };
        // Whoever waits needs only the first one.
        let _ = say.try_send(answer);
    });
    let request = kept.clone();
    task::spawn_blocking(move || {
        bridge::order(&Question::PushBegin {
            through: &request.through,
            token: &request.token,
            key: &request.server,
        });
    })
    .await
    .ok()?;
    let endpoint = timeout(PATIENCE, said.recv()).await.ok()???;
    Some(PushAddress { endpoint, keys })
}

/// Something was delivered while nobody looks at the app. Waits, but not for the network.
pub(crate) fn receive(token: &str, sealed: &[u8]) {
    // Any app can say anything here.
    let Some(kept) = Kept::load().filter(|kept| kept.token == token) else {
        return;
    };
    let Some(text) = kept.keys.open(sealed) else {
        tracing::warn!("a push that is not from the server");
        return;
    };
    let words = load(WORDS).unwrap_or_else(english);
    match read(&text, &words) {
        Some(Told::Show(notice)) => notices::show(&notice, !words.is_silent),
        Some(Told::Missed(notice)) => notices::show_missed(&notice),
        None => tracing::warn!("a push that this version does not know"),
    }
}

/// Before the app said anything else.
fn english() -> PushWords {
    PushWords {
        is_silent: false,
        attachment_only: "Sent an attachment".to_owned(),
        sticker: "Sticker".to_owned(),
        call_title: "Incoming Call".to_owned(),
        call_body: "{{name}} is calling you".to_owned(),
        missed_call_title: "Missed call".to_owned(),
        friend_title: "Friend request".to_owned(),
        friend_body: "{{name}} wants to be your friend".to_owned(),
    }
}
