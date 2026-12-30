//! What people accept before they use the server.

use rstest::rstest;
use serde_json::{Value, json};

use crate::common::{Answer, Person, TestServer, request};

const INSTANCE: &str = "/api/settings/instance";
const OWN: &str = "/api/users/@me/terms";
const TERMS: &str = "/api/instance/terms";

async fn sign_up(server: &TestServer, name: &str, accepted: Value) -> Answer {
    let body = json!({ "username": name, "password": "password123", "acceptedTerms": accepted });
    server.post("/api/auth/register", &body).await
}

/// What the server says about the account when a client connects.
async fn state(person: &Person) -> Value {
    person.connect().await.ready["terms"].clone()
}

async fn decide(admin: &Person, terms: &str) {
    admin
        .patch(INSTANCE, &json!({ "termsOfUse": terms }))
        .await
        .ok();
}

#[rstest]
#[case::nothing(json!({}))]
#[case::only_those_of_the_server(json!({ "server": 1 }))]
#[tokio::test]
async fn nobody_signs_up_without_accepting_the_terms(#[case] accepted: Value) {
    let server = TestServer::start().await;

    let refused = sign_up(&server, "alice", accepted).await;

    assert_eq!(refused.refusal(), (403, "terms_not_accepted".to_owned()));
}

#[tokio::test]
async fn whoever_signed_up_has_nothing_left_to_accept() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;

    assert_eq!(
        state(&alice).await,
        json!({ "accepted": { "veyvox": 1, "server": 0 }, "serverRevision": 0 })
    );
}

#[tokio::test]
async fn everybody_can_read_the_terms_of_the_server() {
    let server = TestServer::start().await;
    let admin = server.person("alice").await;
    let read = async || request(server.address, "GET", TERMS, None, None).await.ok();
    assert_eq!(
        read().await,
        json!({ "revision": 0, "termsOfUse": null, "privacyPolicy": null })
    );

    decide(&admin, " Be kind.\n\nReally. ").await;

    assert_eq!(
        read().await,
        json!({ "revision": 1, "termsOfUse": "Be kind.\n\nReally.", "privacyPolicy": null })
    );
    let info = request(server.address, "GET", "/api/instance/info", None, None).await;
    assert_eq!(info.ok()["termsRevision"], 1);
}

#[tokio::test]
async fn the_revision_grows_only_when_a_text_changes() {
    let server = TestServer::start().await;
    let admin = server.person("alice").await;
    let revision = async || state(&admin).await["serverRevision"].clone();

    decide(&admin, "Be kind.").await;
    decide(&admin, "Be kind.").await;
    let change = json!({ "instanceName": "Garden" });
    admin.patch(INSTANCE, &change).await.ok();
    assert_eq!(revision().await, 1);

    decide(&admin, "Be very kind.").await;
    assert_eq!(revision().await, 2);

    decide(&admin, "").await;
    assert_eq!(revision().await, 0);

    // Not a number that somebody accepted already.
    decide(&admin, "Be kind.").await;
    assert_eq!(revision().await, 4);
}

#[tokio::test]
async fn signing_up_needs_the_terms_that_the_server_has_now() {
    let server = TestServer::start().await;
    let admin = server.person("alice").await;
    decide(&admin, "Be kind.").await;

    let outdated = sign_up(&server, "bob", json!({ "veyvox": 1 })).await;
    assert_eq!(outdated.refusal(), (409, "terms_changed".to_owned()));

    let bob = sign_up(&server, "bob", json!({ "veyvox": 1, "server": 1 })).await;
    assert_eq!(bob.status, 201);
}

#[tokio::test]
async fn an_account_accepts_new_terms_later() {
    let server = TestServer::start().await;
    let (admin, bob) = (server.person("alice").await, server.person("bob").await);
    decide(&admin, "Be kind.").await;

    let outdated = bob.put(OWN, &json!({ "veyvox": 1, "server": 0 })).await;
    assert_eq!(outdated.refusal(), (409, "terms_changed".to_owned()));
    let accepted = json!({ "veyvox": 1, "server": 1 });
    bob.put(OWN, &accepted).await.ok();

    assert_eq!(
        state(&bob).await,
        json!({ "accepted": accepted, "serverRevision": 1 })
    );
    let stranger = request(server.address, "PUT", OWN, None, Some(&accepted)).await;
    assert_eq!(stranger.status, 401);
}

#[tokio::test]
async fn terms_that_are_too_long_are_refused() {
    let server = TestServer::start().await;
    let admin = server.person("alice").await;
    let change = |length: usize| json!({ "privacyPolicy": "a".repeat(length) });

    assert_eq!(
        admin.patch(INSTANCE, &change(100_001)).await.refusal(),
        (400, "terms_too_long".to_owned())
    );
    assert_eq!(admin.patch(INSTANCE, &change(100_000)).await.status, 200);
}

#[tokio::test]
async fn what_a_deleted_account_accepted_is_forgotten() {
    let server = TestServer::start().await;
    let (_admin, bob) = (server.person("alice").await, server.person("bob").await);

    bob.delete_with(
        "/api/users/@me",
        &json!({ "username": "bob", "password": "password123" }),
    )
    .await
    .ok();

    let kept: i64 = server
        .app
        .store
        .read(|connection| {
            let count = "SELECT count(*) FROM accepted_terms";
            Ok::<_, veyvox_store::StoreError>(connection.query_row(count, [], |row| row.get(0))?)
        })
        .await
        .unwrap();
    assert_eq!(kept, 1);
}
