//! The tokens of a bot: making, listing and ending them, and what they let in.

use serde_json::{Value, json};
use veyvox_domain::permissions::Permissions;

use crate::{
    bots::{bot, path},
    common::{Person, Socket, TestServer},
    place::Place,
};

/// The same bot with another token.
async fn with_token(owner: &Person, bot: &Person, name: &str) -> (Person, Value) {
    let made = owner
        .post(&path(bot, "/tokens"), &json!({ "name": name }))
        .await;
    assert_eq!(made.status, 201);
    let made = made.json();
    let token = made["token"].as_str().unwrap().to_owned();
    (
        Person {
            token,
            ..bot.clone()
        },
        made,
    )
}

async fn can_sign_in(bot: &Person) -> bool {
    bot.get("/api/users/@me").await.status == 200
}

/// Turns a bot into one from before there were tokens and returns its session.
async fn made_before_tokens(place: &Place, owner: &Person) -> Person {
    let radio = bot(owner, "radio").await;
    // Its session is that of a person, who then turns out to be a bot.
    let session = place.server.person("stand_in").await;
    let (app, bot_id) = (place.server.app.clone(), session.id.parse().unwrap());
    let sql = format!(
        "DELETE FROM bot_tokens; DELETE FROM users WHERE id = {}; \
         UPDATE users SET is_bot = 1, bot_owner_id = {} WHERE id = {}",
        radio.id, owner.id, session.id
    );
    let changed = place.server.app.store.write(move |write| {
        write
            .execute_batch(&sql)
            .map_err(veyvox_store::StoreError::from)?;
        app.facts.refresh_account(write, bot_id)
    });
    changed.await.unwrap();
    session
}

#[tokio::test]
async fn tokens_are_listed_without_their_secret_and_with_their_last_use() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let radio = bot(&alice, "radio").await;
    let (second, made) = with_token(&alice, &radio, " second ").await;
    assert_eq!(
        (&made["name"], &made["lastUsedAt"]),
        (&json!("second"), &Value::Null)
    );
    assert!(can_sign_in(&second).await);

    let list = alice.get(&path(&radio, "/tokens")).await;

    let secret = second.token.split_once('.').unwrap().1;
    assert!(!list.text.contains(secret));
    let list = list.ok();
    assert_eq!(list["legacy"], false);
    let tokens = list["tokens"].as_array().unwrap();
    let (used, unused): (Vec<_>, Vec<_>) = tokens
        .iter()
        .partition(|token| token["lastUsedAt"].is_i64());
    assert_eq!((used.len(), unused.len()), (1, 1));
    assert_eq!(used[0]["id"], made["id"]);
    assert_eq!(unused[0]["name"], Value::Null);
}

#[tokio::test]
async fn a_bot_has_five_tokens_at_most() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let radio = bot(&alice, "radio").await;
    for number in 0..4 {
        with_token(&alice, &radio, &number.to_string()).await;
    }

    let refused = alice.post(&path(&radio, "/tokens"), &json!({})).await;

    assert_eq!(
        refused.refusal(),
        (400, "bot_token_limit_reached".to_owned())
    );
    assert_eq!(refused.json()["details"], json!({ "max": 5 }));
}

#[tokio::test]
async fn a_token_needs_no_name_but_a_short_one() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let radio = bot(&alice, "radio").await;

    for name in [" ".to_owned(), "x".repeat(33)] {
        let refused = alice
            .post(&path(&radio, "/tokens"), &json!({ "name": name }))
            .await;
        assert_eq!(
            refused.refusal(),
            (400, "bot_token_name_invalid".to_owned())
        );
        assert_eq!(refused.json()["details"], json!({ "max": 32 }));
    }
    let without_a_body = crate::common::request(
        server.address,
        "POST",
        &path(&radio, "/tokens"),
        Some(&alice.token),
        None,
    )
    .await;
    assert_eq!(without_a_body.ok()["name"], Value::Null);
}

#[tokio::test]
async fn one_token_ends_and_the_others_stay() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let radio = bot(&alice, "radio").await;
    let (second, made) = with_token(&alice, &radio, "second").await;
    let mut connected = radio.connect().await;
    let ending = path(&radio, &format!("/tokens/{}", made["id"].as_str().unwrap()));

    assert_eq!(alice.delete(&ending).await.ok(), json!({ "success": true }));

    // Whoever is connected does not know with which token.
    while connected.next().await.is_some() {}
    assert!(!can_sign_in(&second).await);
    assert!(can_sign_in(&radio).await);
    assert_eq!(
        alice.delete(&ending).await.refusal(),
        (404, "bot_token_not_found".to_owned())
    );
}

#[tokio::test]
async fn a_token_of_another_bot_is_not_found() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let (radio, echo) = (bot(&alice, "radio").await, bot(&alice, "echo").await);
    let id = echo
        .token
        .trim_start_matches("bsb_")
        .split('.')
        .next()
        .unwrap();

    let refused = alice.delete(&path(&radio, &format!("/tokens/{id}"))).await;

    assert_eq!(refused.refusal(), (404, "bot_token_not_found".to_owned()));
    assert!(can_sign_in(&echo).await);
}

#[tokio::test]
async fn a_reset_ends_every_token_and_makes_one() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let radio = bot(&alice, "radio").await;
    let (second, _) = with_token(&alice, &radio, "second").await;
    let mut connected = second.connect().await;

    let reset = alice.post(&path(&radio, "/token"), &json!({})).await.ok();

    while connected.next().await.is_some() {}
    assert!(!can_sign_in(&radio).await && !can_sign_in(&second).await);
    let new = Person {
        token: reset["token"].as_str().unwrap().to_owned(),
        ..radio.clone()
    };
    assert!(can_sign_in(&new).await);
    let list = alice.get(&path(&radio, "/tokens")).await.ok();
    assert_eq!(list["tokens"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn the_first_token_ends_what_a_bot_had_before_for_good() {
    let place = Place::new(Permissions::empty()).await;
    let old = made_before_tokens(&place, &place.bob).await;
    assert!(can_sign_in(&old).await);
    assert_eq!(
        place.bob.get(&path(&old, "/tokens")).await.ok(),
        json!({ "tokens": [], "legacy": true })
    );
    let mut connected = old.connect().await;

    let (new, made) = with_token(&place.bob, &old, "new").await;

    while connected.next().await.is_some() {}
    assert!(!can_sign_in(&old).await);
    assert!(can_sign_in(&new).await);

    let id = made["id"].as_str().unwrap();
    place
        .bob
        .delete(&path(&old, &format!("/tokens/{id}")))
        .await
        .ok();
    assert!(!can_sign_in(&new).await);
    assert!(!can_sign_in(&old).await);
    assert_eq!(
        place.bob.get(&path(&old, "/tokens")).await.ok(),
        json!({ "tokens": [], "legacy": false })
    );
}

#[tokio::test]
async fn another_token_does_not_disconnect_a_bot() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let radio = bot(&alice, "radio").await;
    let mut connected = radio.connect().await;

    with_token(&alice, &radio, "second").await;

    connected.drain().await;
}

#[tokio::test]
async fn a_token_is_connected_once_and_each_token_for_itself() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let radio = bot(&alice, "radio").await;
    let (second, _) = with_token(&alice, &radio, "second").await;
    let mut first = radio.connect().await;

    let mut again = Socket::open(server.address).await;
    again
        .send(&json!({ "type": "auth", "token": radio.token }))
        .await;
    assert_eq!(again.wait_for("error").await["code"], "bot_token_in_use");
    assert_eq!(again.next().await, None);

    second.connect().await.drain().await;
    first.drain().await;
}

#[tokio::test]
async fn a_bot_signs_in_with_the_scheme_other_platforms_use() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let radio = bot(&alice, "radio").await;
    let request = format!(
        "GET /api/users/@me HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\nAuthorization: Bot {}\r\n\r\n",
        radio.token
    );

    let own = crate::common::exchange(server.address, request.as_bytes())
        .await
        .ok();

    assert_eq!(own["id"], radio.id);
}
