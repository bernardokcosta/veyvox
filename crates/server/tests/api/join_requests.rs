//! Asking to join a space, and the answer.

use crate::{
    common::Person,
    spaces::{Home, kinds, told},
};
use serde_json::{Value, json};
use veyvox_domain::permissions::Permissions;

/// A space that is joined by request, and Dave who is outside.
async fn home() -> (Home, Person) {
    let home = Home::start().await;
    let dave = home.server.person("dave").await;
    home.alice
        .patch(&home.path(""), &json!({ "visibility": "request" }))
        .await
        .ok();
    (home, dave)
}

/// Asks to join and returns the path of the request.
async fn ask(home: &Home, person: &Person) -> String {
    let request = person
        .post(&home.path("/request-join"), &json!({}))
        .await
        .ok();
    home.path(&format!(
        "/join-requests/{}",
        request["id"].as_str().unwrap()
    ))
}

#[tokio::test]
async fn a_request_reaches_only_who_can_answer_it() {
    let (home, dave) = home().await;
    home.allow(&home.bob, Permissions::MANAGE_SPACE).await;
    let mut alice = home.alice.connect().await;
    let mut bob = home.bob.connect().await;
    let mut carol = home.carol.connect().await;

    let answer = dave
        .post(
            &home.path("/request-join"),
            &json!({ "message": format!("  {}", "m".repeat(600)) }),
        )
        .await;

    assert_eq!(answer.status, 201);
    let request = answer.json();
    assert_eq!(request["message"], "m".repeat(500));
    assert_eq!(request["status"], "pending");
    assert_eq!(request["user"]["username"], "dave");
    let shown = alice.wait_for("join_request_received").await;
    assert_eq!(shown["request"], request);
    assert_eq!(kinds(&mut bob).await, ["join_request_received"]);
    assert_eq!(kinds(&mut carol).await, [""; 0]);
}

#[tokio::test]
async fn an_accepted_request_lets_somebody_in_with_all_they_need() {
    let (home, dave) = home().await;
    let request = ask(&home, &dave).await;
    let mut own = dave.connect().await;
    let mut bob = home.bob.connect().await;

    let answer = home
        .alice
        .patch(&request, &json!({ "action": "accept" }))
        .await
        .ok();
    let events = told(&mut own).await;

    assert_eq!(answer["status"], "accepted");
    assert_eq!(answer["decidedBy"], home.alice.id);
    assert_eq!(events[0]["type"], "member_joined");
    assert_eq!(events[1]["type"], "join_request_accepted");
    assert_eq!(events[1]["space"]["id"], home.id);
    assert_eq!(events[1]["space"]["members"].as_array().unwrap().len(), 4);
    assert_eq!(events[1]["space"], home.seen_by(&dave).await);
    assert_eq!(kinds(&mut bob).await, ["member_joined"]);

    let again = home
        .alice
        .patch(&request, &json!({ "action": "decline" }))
        .await;
    assert_eq!(again.refusal(), (400, "join_request_decided".to_owned()));
}

#[tokio::test]
async fn a_declined_request_is_told_and_can_be_made_again() {
    let (home, dave) = home().await;
    let request = ask(&home, &dave).await;
    let mut own = dave.connect().await;

    home.alice
        .patch(&request, &json!({ "action": "decline" }))
        .await
        .ok();

    let event = own.wait_for("join_request_declined").await;
    assert_eq!(event["request"]["status"], "declined");
    assert_eq!(dave.get(&home.path("")).await.refusal().0, 403);
    ask(&home, &dave).await;
}

#[tokio::test]
async fn somebody_who_came_in_another_way_is_not_added_again() {
    let (home, dave) = home().await;
    let request = ask(&home, &dave).await;
    home.server.join(&dave, &home.id).await;
    let mut bob = home.bob.connect().await;

    let answer = home
        .alice
        .patch(&request, &json!({ "action": "accept" }))
        .await
        .ok();

    assert_eq!(answer["status"], "accepted");
    assert_eq!(kinds(&mut bob).await, [""; 0]);
}

#[tokio::test]
async fn a_request_that_cannot_be_is_refused() {
    let (home, dave) = home().await;
    let path = home.path("/request-join");
    ask(&home, &dave).await;

    let twice = dave.post(&path, &json!({})).await;
    let member = home.bob.post(&path, &json!({})).await;
    let nowhere = dave.post("/api/spaces/12/request-join", &json!({})).await;
    home.alice
        .post(&home.path("/bans"), &json!({ "userId": dave.id }))
        .await
        .ok();
    let banned = dave.post(&path, &json!({})).await;
    home.alice
        .patch(&home.path(""), &json!({ "visibility": "private" }))
        .await
        .ok();
    let private = dave.post(&path, &json!({})).await;

    assert_eq!(twice.refusal(), (409, "join_request_pending".to_owned()));
    assert_eq!(member.refusal(), (409, "already_member".to_owned()));
    assert_eq!(nowhere.refusal(), (404, "space_not_found".to_owned()));
    assert_eq!(banned.refusal(), (403, "user_banned".to_owned()));
    assert_eq!(private.refusal(), (403, "space_not_requestable".to_owned()));
}

#[tokio::test]
async fn asking_again_and_again_is_slowed_down() {
    let (home, dave) = home().await;
    for _ in 0..5 {
        let request = ask(&home, &dave).await;
        home.alice
            .patch(&request, &json!({ "action": "decline" }))
            .await
            .ok();
    }

    let answer = dave.post(&home.path("/request-join"), &json!({})).await;

    assert_eq!(answer.status, 429);
}

#[tokio::test]
async fn requests_are_listed_by_what_became_of_them() {
    let (home, dave) = home().await;
    let request = ask(&home, &dave).await;
    let list = home.path("/join-requests");
    let count = |answer: Value| answer["requests"].as_array().unwrap().len();

    let waiting = home.alice.get(&list).await.ok();
    assert_eq!(waiting["requests"][0]["user"]["username"], "dave");
    home.alice
        .patch(&request, &json!({ "action": "decline" }))
        .await
        .ok();

    assert_eq!(count(home.alice.get(&list).await.ok()), 0);
    let declined = format!("{list}?status=declined");
    assert_eq!(count(home.alice.get(&declined).await.ok()), 1);
    let own = "/api/users/@me/join-requests";
    assert_eq!(count(dave.get(own).await.ok()), 1);
    assert_eq!(
        count(dave.get(&format!("{own}?status=pending")).await.ok()),
        0
    );
    assert_eq!(count(home.bob.get(own).await.ok()), 0);
    for refused in [
        dave.get(&format!("{own}?status=maybe")).await,
        home.alice.get(&format!("{list}?status=maybe")).await,
    ] {
        assert_eq!(refused.refusal(), (400, "validation_failed".to_owned()));
    }
}

#[tokio::test]
async fn only_managers_of_the_space_see_and_answer_its_requests() {
    let (home, dave) = home().await;
    let request = ask(&home, &dave).await;
    let accept = json!({ "action": "accept" });
    let other = dave
        .post("/api/spaces", &json!({ "name": "Other" }))
        .await
        .ok();
    let elsewhere = request.replace(&home.id, other["id"].as_str().unwrap());

    let list = home.bob.get(&home.path("/join-requests")).await;
    let member = home.bob.patch(&request, &accept).await;
    let themself = dave.patch(&request, &accept).await;
    let through_another = dave.patch(&elsewhere, &accept).await;
    let no_answer = home
        .alice
        .patch(&request, &json!({ "action": "maybe" }))
        .await;

    assert_eq!(list.refusal(), (403, "missing_permission".to_owned()));
    assert_eq!(member.refusal(), (403, "missing_permission".to_owned()));
    assert_eq!(themself.refusal(), (403, "missing_permission".to_owned()));
    assert_eq!(
        through_another.refusal(),
        (404, "join_request_not_found".to_owned())
    );
    assert_eq!(no_answer.refusal(), (400, "validation_failed".to_owned()));
    home.root.patch(&request, &accept).await.ok();
}
