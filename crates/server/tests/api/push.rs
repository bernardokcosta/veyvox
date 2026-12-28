//! Notifications for people whose client is closed, as their browsers get them.

use std::{
    collections::BTreeSet,
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicU16, Ordering},
    },
    time::Duration,
};

use aes_gcm::{Aes128Gcm, KeyInit as _, Nonce, aead::Aead as _};
use axum::{
    Router,
    body::Bytes,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::post,
};
use base64::{Engine as _, prelude::BASE64_URL_SAFE_NO_PAD};
use hkdf::Hkdf;
use p256::{PublicKey, SecretKey};
use rstest::rstest;
use serde_json::{Value, json};
use sha2::Sha256;
use tokio::{net::TcpListener, sync::mpsc, time::timeout};
use veyvox_domain::permissions::Permissions;
use veyvox_services::{App, Settings};

use crate::{
    bots::bot,
    common::{Person, TestServer},
    place::Place,
};

const PATH: &str = "/api/push/subscriptions";

/// One request at the push service.
struct Request {
    device: String,
    headers: HeaderMap,
    body: Bytes,
}

/// A push service on this machine.
struct Service {
    address: SocketAddr,
    answer: Arc<AtomicU16>,
    requests: mpsc::UnboundedReceiver<Request>,
}

type Inbox = (mpsc::UnboundedSender<Request>, Arc<AtomicU16>);

async fn receive(
    State((inbox, answer)): State<Inbox>,
    Path(device): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> StatusCode {
    inbox
        .send(Request {
            device,
            headers,
            body,
        })
        .unwrap();
    StatusCode::from_u16(answer.load(Ordering::SeqCst)).unwrap()
}

impl Service {
    async fn start() -> Self {
        let (inbox, requests) = mpsc::unbounded_channel();
        let answer = Arc::new(AtomicU16::new(201));
        let service = Router::new()
            .route("/{device}", post(receive))
            .with_state((inbox, Arc::clone(&answer)));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, service).await });
        Self {
            address,
            answer,
            requests,
        }
    }

    async fn next(&mut self) -> Request {
        timeout(Duration::from_secs(10), self.requests.recv())
            .await
            .unwrap()
            .unwrap()
    }

    /// The browsers the next notifications reach.
    async fn reached(&mut self, count: usize) -> BTreeSet<String> {
        let mut reached = BTreeSet::new();
        for _ in 0..count {
            reached.insert(self.next().await.device);
        }
        reached
    }
}

/// A browser and its keys.
struct Browser {
    endpoint: String,
    secret: SecretKey,
}

const AUTH: [u8; 16] = [7; 16];

fn encode(bytes: &[u8]) -> String {
    BASE64_URL_SAFE_NO_PAD.encode(bytes)
}

fn hkdf<const LENGTH: usize>(salt: &[u8], input: &[u8], info: &[u8]) -> [u8; LENGTH] {
    let mut output = [0; LENGTH];
    Hkdf::<Sha256>::new(Some(salt), input)
        .expand(info, &mut output)
        .unwrap();
    output
}

impl Browser {
    /// `seed` is one of 1 to 255.
    fn new(service: &Service, name: &str, seed: u8) -> Self {
        Self {
            endpoint: format!("http://{}/{name}", service.address),
            secret: SecretKey::from_slice(&[seed; 32]).unwrap(),
        }
    }

    fn registration(&self) -> Value {
        let key = encode(&self.secret.public_key().to_sec1_bytes());
        json!({ "endpoint": self.endpoint, "keys": { "p256dh": key, "auth": encode(&AUTH) } })
    }

    async fn register(&self, person: &Person) {
        let answer = person.put(PATH, &self.registration()).await;
        assert_eq!((answer.status, answer.text.as_str()), (204, ""));
    }

    /// What the service worker reads.
    fn open(&self, body: &[u8]) -> Value {
        let (salt, rest) = body.split_at(16);
        let (sender, encrypted) = rest[5..].split_at(65);
        assert_eq!(rest[..5], [0, 0, 16, 0, 65]);
        let own = self.secret.public_key().to_sec1_bytes();
        let shared = self
            .secret
            .diffie_hellman(&PublicKey::from_sec1_bytes(sender).unwrap());

        let info = [b"WebPush: info\0".as_slice(), &own, sender].concat();
        let input: [u8; 32] = hkdf(&AUTH, shared.raw_secret_bytes(), &info);
        let key: [u8; 16] = hkdf(salt, &input, b"Content-Encoding: aes128gcm\0");
        let nonce: [u8; 12] = hkdf(salt, &input, b"Content-Encoding: nonce\0");
        let text = Aes128Gcm::new(&key.into())
            .decrypt(&Nonce::from(nonce), encrypted)
            .unwrap();
        serde_json::from_slice(text.strip_suffix(&[2]).unwrap()).unwrap()
    }
}

/// A server that can push to this machine, and a push service on it.
async fn start() -> (Place, Service) {
    let server = TestServer::start_with(|config| {
        config.settings.links_reach_this_machine = true;
    });
    let place = Place::on(server.await, Permissions::MENTION_EVERYONE).await;
    (place, Service::start().await)
}

/// Lets each of these have a browser of this name.
async fn subscribe(service: &Service, people: &[(&Person, &str)]) {
    for (person, name) in people {
        Browser::new(service, name, 1).register(person).await;
    }
}

async fn edit(person: &Person, path: String, change: Value) {
    person.patch(&path, &change).await.ok();
}

fn space_settings(place: &Place) -> String {
    format!("/api/spaces/{}/notification-settings", place.id)
}

fn names(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[tokio::test]
async fn a_direct_message_reaches_a_closed_browser_and_the_service_cannot_read_it() {
    let (place, mut service) = start().await;
    let phone = Browser::new(&service, "phone", 3);
    phone.register(&place.bob).await;
    subscribe(&service, &[(&place.owner, "author")]).await;
    let dm = place.dm(&[&place.owner, &place.bob]).await;

    let sent = place
        .owner
        .post(
            &format!("/api/dm/{dm}/messages"),
            &json!({ "content": "**hi** <@1>" }),
        )
        .await
        .ok();

    let request = service.next().await;
    assert_eq!(request.device, "phone");
    assert_eq!(
        phone.open(&request.body),
        json!({
            "v": 1, "kind": "message", "tag": format!("msg:{dm}"), "id": sent["id"], "channelId": dm,
            "spaceId": null, "authorName": "alice", "channelName": null, "spaceName": null,
            "text": "hi @\u{2026}", "sticker": false,
        })
    );
    let header = |name: &str| request.headers[name].to_str().unwrap();
    assert_eq!(
        ["content-encoding", "content-type", "ttl", "urgency"].map(header),
        ["aes128gcm", "application/octet-stream", "86400", "high"]
    );
    assert_eq!(header("topic").len(), 32);
    let key = place.bob.get("/api/push/config").await.ok()["publicKey"].clone();
    let authorization = header("authorization");
    assert!(
        authorization.starts_with("vapid t=") && authorization.ends_with(key.as_str().unwrap())
    );
}

#[tokio::test]
async fn a_channel_reaches_who_is_mentioned_and_not_its_author() {
    let (place, mut service) = start().await;
    let people = [
        (&place.owner, "owner"),
        (&place.moderator, "moderator"),
        (&place.bob, "bob"),
        (&place.admin, "outside"),
    ];
    subscribe(&service, &people).await;

    place_write(&place, "nobody is meant").await;
    place_write(&place, &format!("<@{}>", place.bob.id)).await;
    assert_eq!(service.next().await.device, "bob");

    place_write(&place, &format!("<@&{}> <@&owner>", place.role)).await;
    assert_eq!(service.next().await.device, "owner");

    place_write(&place, "@everyone").await;
    assert_eq!(service.reached(2).await, names(&["bob", "owner"]));
    assert!(service.requests.try_recv().is_err());
}

/// The moderator writes, who may mention everybody.
async fn place_write(place: &Place, content: &str) {
    place.write(&place.moderator, &place.text, content).await;
}

#[tokio::test]
async fn a_message_in_a_channel_names_what_it_mentions() {
    let (place, mut service) = start().await;
    let phone = Browser::new(&service, "bob", 9);
    phone.register(&place.bob).await;
    place
        .sql(format!(
            "UPDATE space_members SET nickname = 'Bobby' WHERE user_id = {}",
            place.bob.id
        ))
        .await;

    let content = format!(
        "# hi <@{}> and <@&{}> {}",
        place.bob.id,
        place.role,
        "x".repeat(400)
    );
    place_write(&place, &content).await;

    let told = phone.open(&service.next().await.body);
    let text = told["text"].as_str().unwrap();
    assert!(text.starts_with("hi @Bobby and @role xxx"), "{text}");
    assert!(text.ends_with('\u{2026}') && text.chars().count() == 200);
    assert_eq!(
        (&told["spaceId"], &told["spaceName"], &told["channelName"]),
        (&json!(place.id), &json!("Here"), &json!("general"))
    );
}

#[tokio::test]
async fn people_are_told_what_they_want_to_be_told() {
    let (place, mut service) = start().await;
    let people = [(&place.owner, "owner"), (&place.bob, "bob")];
    subscribe(&service, &people).await;
    let mention = format!("<@{}> <@{}>", place.bob.id, place.owner.id);
    let of_channel = format!("/api/channels/{}/notification-settings", place.text);
    let set = |change: Value| edit(&place.bob, space_settings(&place), change);

    set(json!({ "level": "all" })).await;
    place_write(&place, "anything").await;
    assert_eq!(service.next().await.device, "bob");

    // The channel comes before its space.
    edit(
        &place.bob,
        of_channel.clone(),
        json!({ "level": "nothing" }),
    )
    .await;
    place_write(&place, &mention).await;
    assert_eq!(service.next().await.device, "owner");

    edit(&place.bob, of_channel, json!({ "level": null })).await;
    set(json!({ "mute": "1h" })).await;
    place_write(&place, &mention).await;
    assert_eq!(service.next().await.device, "owner");

    set(json!({ "level": "mentions", "mute": null, "suppressEveryone": true, "suppressRoles": true }))
        .await;
    place_write(&place, "@everyone").await;
    assert_eq!(service.next().await.device, "owner");
    place_write(&place, &mention).await;
    assert_eq!(service.reached(2).await, names(&["bob", "owner"]));

    place
        .sql(format!(
            "UPDATE users SET chosen_status = 'dnd' WHERE id = {}",
            place.bob.id
        ))
        .await;
    place_write(&place, &mention).await;
    assert_eq!(service.next().await.device, "owner");
    assert!(service.requests.try_recv().is_err());
}

#[rstest]
#[case::hidden(Permissions::VIEW_CHANNEL)]
#[case::without_what_was_written(Permissions::READ_MESSAGE_HISTORY)]
#[tokio::test]
async fn nobody_is_told_of_a_channel_they_cannot_read(#[case] denied: Permissions) {
    let (place, mut service) = start().await;
    let people = [(&place.owner, "owner"), (&place.bob, "bob")];
    subscribe(&service, &people).await;
    let none = Permissions::empty();
    let id = &place.bob.id;
    place
        .set(&place.owner, &place.text, "member", id, none, denied)
        .await
        .ok();

    place_write(
        &place,
        &format!("<@{}> <@{}>", place.bob.id, place.owner.id),
    )
    .await;

    assert_eq!(service.next().await.device, "owner");
    // Whoever left is told nothing either.
    place
        .set(&place.owner, &place.text, "member", id, none, none)
        .await
        .ok();
    let own = format!("/api/spaces/{}/members/{}", place.id, place.bob.id);
    assert!(place.bob.delete(&own).await.status < 300);
    place_write(
        &place,
        &format!("<@{}> <@{}>", place.bob.id, place.owner.id),
    )
    .await;
    assert_eq!(service.next().await.device, "owner");
    assert!(service.requests.try_recv().is_err());
}

#[tokio::test]
async fn a_card_of_a_webhook_is_told_by_its_text() {
    let (place, mut service) = start().await;
    let phone = Browser::new(&service, "bob", 9);
    phone.register(&place.bob).await;
    edit(
        &place.bob,
        space_settings(&place),
        json!({ "level": "all" }),
    )
    .await;
    let issued = place
        .owner
        .post(
            &format!("/api/channels/{}/webhooks", place.text),
            &json!({ "name": "Deploys" }),
        )
        .await
        .ok();
    let url = format!(
        "/api/webhooks/{}/{}",
        issued["webhook"]["id"].as_str().unwrap(),
        issued["token"].as_str().unwrap()
    );

    let card = json!({ "embeds": [{ "title": "Build", "description": "passed" }] });
    assert_eq!(place.server.post(&url, &card).await.status, 204);

    let told = phone.open(&service.next().await.body);
    assert_eq!(
        (&told["authorName"], &told["text"]),
        (&json!("Deploys"), &json!("Build \u{2013} passed"))
    );
}

#[tokio::test]
async fn a_sticker_has_no_text() {
    let (place, mut service) = start().await;
    let phone = Browser::new(&service, "bob", 9);
    phone.register(&place.bob).await;
    edit(
        &place.bob,
        space_settings(&place),
        json!({ "level": "all" }),
    )
    .await;

    let asset = "a".repeat(64);
    let sticker = format!("sticker:https://example.com/api/stickers/assets/{asset}.webp");
    place_write(&place, &sticker).await;

    let told = phone.open(&service.next().await.body);
    assert_eq!(
        (&told["text"], &told["sticker"]),
        (&Value::Null, &json!(true))
    );
}

#[tokio::test]
async fn somebody_asked_to_be_friends_is_told() {
    let (place, mut service) = start().await;
    let phone = Browser::new(&service, "bob", 9);
    phone.register(&place.bob).await;

    let asked = json!({ "username": "alice" });
    place
        .moderator
        .post("/api/social/requests", &asked)
        .await
        .ok();
    let asked = json!({ "username": "bob" });
    place.owner.post("/api/social/requests", &asked).await.ok();

    let request = service.next().await;
    assert_eq!(
        phone.open(&request.body),
        json!({ "v": 1, "kind": "friend_request", "tag": format!("friend:{}", place.owner.id), "fromName": "alice" })
    );
    assert_eq!(
        [&request.headers["ttl"], &request.headers["urgency"]],
        ["604800", "normal"]
    );
    assert!(!request.headers.contains_key("topic"));
}

#[tokio::test]
async fn a_call_rings_and_the_missed_call_takes_its_place() {
    let (place, mut service) = start().await;
    let phone = Browser::new(&service, "bob", 9);
    phone.register(&place.bob).await;
    subscribe(
        &service,
        &[(&place.owner, "caller"), (&place.moderator, "declines")],
    )
    .await;
    let dm = place
        .dm(&[&place.owner, &place.bob, &place.moderator])
        .await;
    let mut alice = place.owner.connect().await;
    let mut mallory = place.moderator.connect().await;

    alice
        .send(&json!({ "type": "dm_call_start", "dmChannelId": dm }))
        .await;
    let (one, other) = (service.next().await, service.next().await);
    let ring = if one.device == "bob" { one } else { other };
    let about = |kind: &str| {
        json!({
            "v": 1, "kind": kind, "tag": format!("call:{dm}"), "channelId": dm, "callerName": "alice"
        })
    };
    assert_eq!(phone.open(&ring.body), about("incoming_call"));
    assert_eq!(
        [&ring.headers["ttl"], &ring.headers["urgency"]],
        ["45", "high"]
    );

    mallory
        .send(&json!({ "type": "dm_call_reject", "dmChannelId": dm }))
        .await;
    mallory.drain().await;
    alice
        .send(&json!({ "type": "dm_call_end", "dmChannelId": dm }))
        .await;
    let missed = service.next().await;
    assert_eq!(phone.open(&missed.body), about("missed_call"));
    assert_eq!(missed.headers["topic"], ring.headers["topic"]);
    assert!(service.requests.try_recv().is_err());
}

#[tokio::test]
async fn a_browser_belongs_to_whoever_registered_it_last() {
    let (place, mut service) = start().await;
    let shared = Browser::new(&service, "shared", 9);
    shared.register(&place.bob).await;
    shared.register(&place.moderator).await;
    subscribe(&service, &[(&place.owner, "owner")]).await;

    // Whoever had it cannot take it away.
    let named = json!({ "endpoint": shared.endpoint });
    assert_eq!(place.bob.delete_with(PATH, &named).await.status, 204);
    let everybody = [&place.bob, &place.owner, &place.moderator];
    let all = everybody.map(|person| format!("<@{}>", person.id)).concat();
    place.write(&place.bob, &place.text, &all).await;
    assert_eq!(service.reached(2).await, names(&["owner", "shared"]));

    assert_eq!(place.moderator.delete_with(PATH, &named).await.status, 204);
    place.write(&place.bob, &place.text, &all).await;
    assert_eq!(service.next().await.device, "owner");
    assert!(service.requests.try_recv().is_err());
}

#[tokio::test]
async fn an_account_has_ten_browsers_the_newest() {
    let (place, service) = start().await;
    for seed in 1..=12 {
        Browser::new(&service, &format!("b{seed}"), seed)
            .register(&place.bob)
            .await;
        place
            .sql("UPDATE push_subscriptions SET registered_at = registered_at - 1000".to_owned())
            .await;
    }

    let count = |filter: &str| {
        place.number(format!(
            "SELECT count(*) FROM push_subscriptions WHERE {filter}"
        ))
    };
    assert_eq!(count("1").await, 10);
    assert_eq!(
        count("endpoint LIKE '%/b1' OR endpoint LIKE '%/b2'").await,
        0
    );
    let refused = async {
        loop {
            let again = Browser::new(&service, "b12", 12).registration();
            let answer = place.bob.put(PATH, &again).await;
            if answer.status != 204 {
                return answer.refusal();
            }
        }
    };
    assert_eq!(refused.await, (429, "rate_limited".into()));
}

#[tokio::test]
async fn a_browser_is_forgotten_with_the_session_it_was_registered_in() {
    let (place, mut service) = start().await;
    let people = [(&place.owner, "owner"), (&place.bob, "bob")];
    subscribe(&service, &people).await;
    let lasts = place
        .number("SELECT max(expires_at) - min(registered_at) FROM push_subscriptions".to_owned())
        .await;
    assert!((2_591_990_000..=2_592_001_000).contains(&lasts), "{lasts}");

    place
        .sql(format!(
            "UPDATE push_subscriptions SET expires_at = 1 WHERE user_id = {}",
            place.bob.id
        ))
        .await;
    place_write(&place, "@everyone").await;

    assert_eq!(service.next().await.device, "owner");
    assert!(service.requests.try_recv().is_err());
}

#[tokio::test]
async fn a_browser_that_is_gone_is_forgotten_and_one_that_fails_is_left_alone() {
    let (place, mut service) = start().await;
    subscribe(&service, &[(&place.bob, "bob")]).await;
    let mention = format!("<@{}>", place.bob.id);
    let count = || place.number("SELECT count(*) FROM push_subscriptions".to_owned());

    service.answer.store(500, Ordering::SeqCst);
    place_write(&place, &mention).await;
    service.next().await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    service.answer.store(410, Ordering::SeqCst);
    place_write(&place, &mention).await;
    subscribe(&service, &[(&place.owner, "owner")]).await;
    place_write(&place, &format!("{mention} <@{}>", place.owner.id)).await;

    assert_eq!(service.next().await.device, "owner");
    for _ in 0..100 {
        if count().await == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(count().await, 1);
    assert!(service.requests.try_recv().is_err());
}

#[tokio::test]
async fn the_key_stays_the_same_and_only_people_get_it() {
    let (place, _) = start().await;

    let (one, other) = tokio::join!(
        place.bob.get("/api/push/config"),
        place.owner.get("/api/push/config")
    );

    let key = one.ok()["publicKey"].clone();
    assert_eq!(key.as_str().unwrap().len(), 87);
    assert_eq!(other.ok(), json!({ "publicKey": key }));
    let signed_out = place.server.get("/api/push/config").await;
    assert_eq!(signed_out.refusal().0, 401);
}

#[rstest]
#[case::no_object(json!([]), "body")]
#[case::no_address(json!({ "endpoint": null }), "endpoint")]
#[case::no_tls(json!({ "endpoint": "http://push.example.com/x" }), "endpoint")]
#[case::this_machine(json!({ "endpoint": "https://127.0.0.1/x" }), "endpoint")]
#[case::a_name_for_this_machine(json!({ "endpoint": "https://localhost/x" }), "endpoint")]
#[case::the_own_network(json!({ "endpoint": "https://192.168.1.1/x" }), "endpoint")]
#[case::with_a_password(json!({ "endpoint": "https://a:b@push.example.com/x" }), "endpoint")]
#[case::no_keys(json!({ "keys": "x" }), "keys")]
#[case::a_short_key(json!({ "keys": { "p256dh": "AAAA", "auth": "x" } }), "keys.p256dh")]
#[case::a_short_secret(json!({ "keys": { "auth": "AAAA" } }), "keys.auth")]
#[tokio::test]
async fn a_wrong_registration_names_the_field(#[case] change: Value, #[case] field: &str) {
    // Not one that reaches this machine.
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let key = SecretKey::from_slice(&[1; 32]).unwrap().public_key();
    let mut sent = json!({
        "endpoint": "https://8.8.8.8/x",
        "keys": { "p256dh": encode(&key.to_sec1_bytes()), "auth": encode(&AUTH) },
    });
    match change.as_object() {
        Some(change) => {
            for (name, value) in change {
                match value.as_object() {
                    Some(inner) => {
                        for (name, value) in inner {
                            sent["keys"][name] = value.clone();
                        }
                    }
                    None => sent[name] = value.clone(),
                }
            }
        }
        None => sent = change,
    }

    let answer = alice.put(PATH, &sent).await;

    let error: Value = serde_json::from_str(&answer.text).unwrap();
    assert_eq!(answer.status, 400);
    assert_eq!(error["code"], "validation_failed", "{error}");
    assert!(
        answer.text.contains(&format!("\"field\":\"{field}\"")),
        "{error}"
    );
}

#[tokio::test]
async fn a_bot_and_who_is_not_signed_in_register_nothing() {
    let (place, service) = start().await;
    let radio = bot(&place.bob, "radio").await;
    let registration = Browser::new(&service, "x", 1).registration();

    assert_eq!(
        radio.put(PATH, &registration).await.refusal(),
        (403, "forbidden".into())
    );
    let nobody = Person {
        token: "x".to_owned(),
        ..place.bob.clone()
    };
    assert_eq!(nobody.put(PATH, &registration).await.refusal().0, 401);
    assert_eq!(
        place.bob.delete_with(PATH, &json!({})).await.refusal(),
        (400, "validation_failed".into())
    );
}

#[tokio::test]
async fn an_instance_without_push_forgets_every_browser() {
    let (place, service) = start().await;
    subscribe(&service, &[(&place.bob, "bob")]).await;
    let app = &place.server.app;

    let settings = Settings {
        web_push: false,
        ..app.settings.clone()
    };
    App::open(app.store.clone(), settings).await.unwrap();

    let left = place
        .number("SELECT count(*) FROM push_subscriptions".to_owned())
        .await;
    assert_eq!(left, 0);

    let server = TestServer::start_with(|config| config.settings.web_push = false).await;
    let alice = server.person("alice").await;
    assert_eq!(
        alice.get("/api/push/config").await.ok(),
        json!({ "publicKey": null })
    );
    let registration = Browser::new(&service, "x", 1).registration();
    assert_eq!(
        alice.put(PATH, &registration).await.refusal(),
        (403, "push_disabled".into())
    );
}
