//! Friends, requests to be some, and finding people.

use rstest::rstest;
use serde_json::{Value, json};

use crate::{
    common::{Answer, Person, TestServer},
    dms::{befriend, change, three},
};

const REQUESTS: &str = "/api/social/requests";

async fn ask(asker: &Person, username: &str) -> Answer {
    asker.post(REQUESTS, &json!({ "username": username })).await
}

/// The path of a new request to somebody.
async fn asked(asker: &Person, username: &str) -> String {
    let request = ask(asker, username).await.ok();
    format!("{REQUESTS}/{}", request["requestId"].as_str().unwrap())
}

fn names(list: &Value) -> Vec<&str> {
    let list = list.as_array().unwrap().iter();
    list.map(|one| one["username"].as_str().unwrap()).collect()
}

#[tokio::test]
async fn a_request_that_is_accepted_makes_two_people_friends() {
    let server = TestServer::start().await;
    let (alice, bob, _) = three(&server).await;
    let status = json!({ "customStatus": "reading" });
    alice.patch("/api/users/@me", &status).await.ok();
    let (mut asker, mut accepter) = (alice.connect().await, bob.connect().await);

    let answer = ask(&alice, " Bob ").await;
    assert_eq!(answer.status, 201);
    let id = answer.json()["requestId"].clone();
    let sent = asker.wait_for("friend_request_sent").await["request"].clone();
    let received = accepter.wait_for("friend_request_received").await["request"].clone();
    assert_eq!(
        (&sent["id"], &sent["user"]["username"]),
        (&id, &json!("bob"))
    );
    assert_eq!(received["user"]["username"], "alice");
    assert_eq!(received["status"], "pending");
    assert_eq!(alice.get(REQUESTS).await.ok(), json!([sent]));
    assert_eq!(bob.get(REQUESTS).await.ok(), json!([received]));

    let path = format!("{REQUESTS}/{}", id.as_str().unwrap());
    bob.patch(&path, &json!({ "status": "accepted" }))
        .await
        .ok();

    let answered = asker.wait_for("friend_request_accepted").await;
    assert_eq!(answered["requestId"], id);
    assert_eq!(answered["friend"]["username"], "bob");
    let own = accepter.wait_for("friend_request_accepted").await;
    assert_eq!(own["requestId"], id);
    assert_eq!(own["friend"]["username"], "alice");
    assert_eq!(own["friend"]["addedAt"], answered["friend"]["addedAt"]);
    let shown = asker.wait_for("presence_update").await;
    assert_eq!(
        (&shown["userId"], &shown["status"], &shown["activities"]),
        (&json!(bob.id), &json!("online"), &json!([]))
    );
    let shown = loop {
        let shown = accepter.wait_for("presence_update").await;
        if shown["userId"] == json!(alice.id) {
            break shown;
        }
    };
    assert_eq!(shown["activities"][0]["name"], "reading");
    assert_eq!(names(&alice.get("/api/social/friends").await.ok()), ["bob"]);
    let friends = bob.get("/api/social/friends").await.ok();
    assert_eq!(names(&friends), ["alice"]);
    assert_eq!(friends[0]["addedAt"], answered["friend"]["addedAt"]);
    assert_eq!(alice.get(REQUESTS).await.ok(), json!([]));
}

#[tokio::test]
async fn a_request_is_declined_or_taken_back_by_the_right_one() {
    let server = TestServer::start().await;
    let (alice, bob, carol) = three(&server).await;
    let (mut asker, mut asked_one) = (alice.connect().await, bob.connect().await);
    let path = asked(&alice, "bob").await;
    let decline = json!({ "status": "declined" });

    let refusals = [
        (
            alice.patch(&path, &decline).await,
            403,
            "friend_request_not_recipient",
        ),
        (
            carol.patch(&path, &decline).await,
            403,
            "friend_request_not_recipient",
        ),
        (bob.delete(&path).await, 403, "friend_request_not_sender"),
        (
            bob.patch(&path, &json!({ "status": "pending" })).await,
            400,
            "validation_failed",
        ),
        (bob.patch(&path, &json!({})).await, 400, "validation_failed"),
        (
            bob.patch(&format!("{REQUESTS}/1"), &decline).await,
            404,
            "friend_request_not_found",
        ),
        (
            bob.delete(&format!("{REQUESTS}/x")).await,
            404,
            "friend_request_not_found",
        ),
    ];
    for (answer, status, code) in refusals {
        assert_eq!(answer.refusal(), (status, code.to_owned()));
    }

    bob.patch(&path, &decline).await.ok();
    for socket in [&mut asker, &mut asked_one] {
        let declined = socket.wait_for("friend_request_declined").await;
        assert_eq!(declined["userId"], json!(bob.id));
    }
    assert_eq!(
        bob.patch(&path, &json!({ "status": "accepted" }))
            .await
            .refusal(),
        (400, "friend_request_not_pending".to_owned())
    );
    assert_eq!(alice.get("/api/social/friends").await.ok(), json!([]));

    let path = asked(&alice, "bob").await;
    alice.delete(&path).await.ok();
    for socket in [&mut asker, &mut asked_one] {
        let cancelled = socket.wait_for("friend_request_cancelled").await;
        assert_eq!(cancelled["userId"], json!(alice.id));
    }
    assert_eq!(bob.get(REQUESTS).await.ok(), json!([]));
}

#[tokio::test]
async fn a_request_that_makes_no_sense_is_refused() {
    let server = TestServer::start().await;
    let (alice, bob, carol) = three(&server).await;
    let gone = server.person("gone").await;
    gone.delete_with(
        "/api/users/@me",
        &json!({ "username": "gone", "password": "password123" }),
    )
    .await
    .ok();
    let bot = "INSERT INTO users (id, username, password_hash, is_bot, created_at) VALUES (9, 'bot', '', 1, 0)";
    change(&server, bot.to_owned()).await;
    let app = server.app.clone();
    let refresh = server
        .app
        .store
        .write(move |write| app.facts.refresh_account(write, "9".parse().unwrap()));
    refresh.await.unwrap();
    befriend(&server, &carol, &[&alice]).await;
    ask(&bob, "alice").await.ok();

    let refusals = [
        ("  ", 400, "username_required"),
        ("nobody", 404, "user_not_found"),
        ("gone", 404, "user_not_found"),
        ("bo", 404, "user_not_found"),
        ("alice", 400, "cannot_friend_self"),
        ("bot", 400, "bots_no_friends"),
        ("carol", 400, "already_friends"),
        ("bob", 400, "friend_request_pending"),
    ];
    for (name, status, code) in refusals {
        assert_eq!(ask(&alice, name).await.refusal(), (status, code.to_owned()));
    }
    assert_eq!(
        ask(&bob, "alice").await.refusal().1,
        "friend_request_pending"
    );
}

#[tokio::test]
async fn two_people_who_ask_each_other_at_once_have_one_request() {
    let server = TestServer::start().await;
    let (alice, bob, _) = three(&server).await;

    let (one, other) = tokio::join!(ask(&alice, "bob"), ask(&bob, "alice"));

    let mut statuses = [one.status, other.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [201, 400]);
    assert_eq!(alice.get(REQUESTS).await.ok().as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn either_of_two_friends_ends_it_and_can_no_longer_invite_the_other() {
    let server = TestServer::start().await;
    let (alice, bob, carol) = three(&server).await;
    befriend(&server, &alice, &[&bob, &carol]).await;
    let (mut socket, mut own) = (alice.connect().await, bob.connect().await);
    let path = format!("/api/social/friends/{}", alice.id);

    bob.delete(&path).await.ok();

    assert_eq!(
        socket.wait_for("friend_removed").await["userId"],
        json!(bob.id)
    );
    assert_eq!(
        own.wait_for("friend_removed").await["userId"],
        json!(alice.id)
    );
    assert_eq!(
        names(&alice.get("/api/social/friends").await.ok()),
        ["carol"]
    );
    assert_eq!(
        bob.delete(&path).await.refusal(),
        (404, "not_friends".to_owned())
    );
    let users = json!({ "users": [{ "id": bob.id }, { "id": carol.id }] });
    assert_eq!(
        alice.post("/api/dm/group", &users).await.refusal().1,
        "not_a_friend"
    );
}

#[tokio::test]
async fn people_are_found_unless_they_do_not_want_to() {
    let server = TestServer::start().await;
    let (alice, bob, carol) = three(&server).await;
    let name = json!({ "displayName": "Bobby 100%" });
    bob.patch("/api/users/@me", &name).await.ok();
    let find = async |text: &str| {
        let found = alice.get(&format!("/api/social/search?q={text}")).await;
        names(&found.ok())
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };

    assert_eq!(find("BOBB").await, ["bob"]);
    assert_eq!(find("%25").await, ["bob"]);
    assert_eq!(find("alice").await, [""; 0]);
    assert_eq!(find("").await, [""; 0]);
    assert_eq!(find("car").await, ["carol"]);
    let hidden = json!({ "discoverable": false });
    carol.patch("/api/users/@me", &hidden).await.ok();
    assert_eq!(find("car").await, [""; 0]);
}

#[tokio::test]
async fn people_to_discover_come_with_what_one_has_in_common_with_them() {
    let server = TestServer::start().await;
    let (alice, bob, carol) = three(&server).await;
    let dave = server.person("dave").await;
    server.person("erin").await;
    befriend(&server, &carol, &[&alice, &bob]).await;
    let space = alice
        .post("/api/spaces", &json!({ "name": "Home" }))
        .await
        .ok();
    server.join(&dave, space["id"].as_str().unwrap()).await;
    let request = ask(&dave, "alice").await.ok()["requestId"].clone();

    let all = alice.get("/api/social/discover").await.ok();

    assert_eq!(all["total"], 4);
    assert_eq!(names(&all["users"]), ["bob", "erin", "dave", "carol"]);
    let find = |name: &str| {
        let mut users = all["users"].as_array().unwrap().iter();
        users.find(|user| user["username"] == name).unwrap()
    };
    let (of_bob, of_dave) = (find("bob"), find("dave"));
    assert_eq!(
        (&of_bob["mutualFriendCount"], &of_bob["relationship"]),
        (&json!(1), &json!("none"))
    );
    assert!(of_bob.get("requestId").is_none());
    assert_eq!(
        (&of_dave["mutualSpaceCount"], &of_dave["requestId"]),
        (&json!(1), &request)
    );
    assert_eq!(of_dave["relationship"], "inbound_pending");
    assert_eq!(find("carol")["relationship"], "friends");

    let page = alice
        .get("/api/social/discover?q=a&limit=1&offset=1")
        .await
        .ok();
    assert_eq!(page["total"], 2);
    assert_eq!(names(&page["users"]), ["carol"]);
}

#[rstest]
#[case("/api/social/search?q=a")]
#[case("/api/social/discover")]
#[tokio::test]
async fn looking_for_people_has_a_limit(#[case] path: &str) {
    let server = TestServer::start_with(|config| config.disable_rate_limits = false).await;
    let alice = server.person("alice").await;

    for _ in 0..30 {
        alice.get(path).await.ok();
    }

    assert_eq!(
        alice.get(path).await.refusal(),
        (429, "rate_limited".to_owned())
    );
}
