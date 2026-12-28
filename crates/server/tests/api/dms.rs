//! Direct conversations and groups: opening, closing, members, owner, name and
//! picture.

use rstest::rstest;
use serde_json::{Value, json};
use veyvox_store::StoreError;

use crate::common::{Answer, Person, Socket, TestServer};

/// Runs SQL that no route is there for.
pub async fn change(server: &TestServer, sql: String) {
    let write = server
        .app
        .store
        .write(move |write| write.execute_batch(&sql).map_err(StoreError::from));
    write.await.unwrap();
}

/// The number that a query answers.
pub async fn number(server: &TestServer, sql: &'static str) -> i64 {
    let read = server.app.store.read(move |connection| {
        connection
            .query_row(sql, [], |row| row.get(0))
            .map_err(StoreError::from)
    });
    read.await.unwrap()
}

/// Makes everybody a friend of the first.
pub async fn befriend(server: &TestServer, one: &Person, others: &[&Person]) {
    for other in others {
        let (app, one, other) = (
            server.app.clone(),
            one.id.parse().unwrap(),
            other.id.parse().unwrap(),
        );
        let write = server.app.store.write(move |write| {
            write
                .execute(
                    "INSERT INTO friends (user_id, friend_id, created_at) VALUES (?1, ?2, 0)",
                    (one, other),
                )
                .map_err(StoreError::from)?;
            app.facts.set_friends(write, one, other, true);
            Ok::<_, StoreError>(())
        });
        write.await.unwrap();
    }
}

/// The conversation of two people.
pub async fn open(one: &Person, other: &Person) -> String {
    let dm = one
        .post("/api/dm", &json!({ "userId": other.id }))
        .await
        .ok();
    dm["id"].as_str().unwrap().to_owned()
}

/// A group of the first, with their friends.
pub async fn group(server: &TestServer, owner: &Person, others: &[&Person]) -> String {
    befriend(server, owner, others).await;
    let users: Vec<_> = others
        .iter()
        .map(|other| json!({ "id": other.id }))
        .collect();
    let group = owner
        .post("/api/dm/group", &json!({ "users": users }))
        .await
        .ok();
    group["id"].as_str().unwrap().to_owned()
}

/// Three people with an account.
pub async fn three(server: &TestServer) -> (Person, Person, Person) {
    (
        server.person("alice").await,
        server.person("bob").await,
        server.person("carol").await,
    )
}

/// Everything somebody got until now, apart from who came and went.
pub async fn events(socket: &mut Socket) -> Vec<Value> {
    let mut events = socket.drain().await;
    events.retain(|event| event["type"] != "presence_update");
    events
}

/// The types of everything somebody got until now.
pub async fn heard(socket: &mut Socket) -> Vec<String> {
    events(socket).await.iter().map(kind).collect()
}

/// The type of an event, with that of the system message in it.
fn kind(event: &Value) -> String {
    let kind = event["type"].as_str().unwrap();
    match system_event(event) {
        Some(system) => format!("{kind}:{}", system["event"].as_str().unwrap()),
        None => kind.to_owned(),
    }
}

fn system_event(event: &Value) -> Option<Value> {
    let message = &event["message"];
    (message["type"] == "system")
        .then(|| serde_json::from_str(message["content"].as_str().unwrap()).unwrap())
}

fn ids(answer: &Answer) -> Vec<Value> {
    let list = answer.ok();
    list.as_array()
        .unwrap()
        .iter()
        .map(|dm| dm["id"].clone())
        .collect()
}

#[tokio::test]
async fn a_conversation_is_on_the_list_of_whoever_opened_it_and_the_other_hears_nothing() {
    let server = TestServer::start().await;
    let (alice, bob, _) = three(&server).await;
    let mut socket = bob.connect().await;

    let first = alice.post("/api/dm", &json!({ "userId": bob.id })).await;
    let again = alice.post("/api/dm", &json!({ "userId": bob.id })).await;

    assert_eq!((first.status, again.status), (201, 200));
    let dm = first.json();
    assert_eq!(dm, again.json());
    assert_eq!(
        (&dm["ownerId"], &dm["lastMessage"]),
        (&Value::Null, &Value::Null)
    );
    assert_eq!(dm["members"].as_array().unwrap().len(), 2);
    assert_eq!(heard(&mut socket).await, [""; 0]);
    assert_eq!(ids(&alice.get("/api/dm").await), [dm["id"].clone()]);
    assert_eq!(bob.get("/api/dm").await.ok(), json!([]));
    assert_eq!(open(&bob, &alice).await, dm["id"].as_str().unwrap());
    assert_eq!(ids(&bob.get("/api/dm").await), [dm["id"].clone()]);
}

#[tokio::test]
async fn two_people_who_open_it_at_once_get_the_same_conversation() {
    let server = TestServer::start().await;
    let (alice, bob, _) = three(&server).await;
    let (to_bob, to_alice) = (json!({ "userId": bob.id }), json!({ "userId": alice.id }));

    let (one, two, three) = tokio::join!(
        alice.post("/api/dm", &to_bob),
        bob.post("/api/dm", &to_alice),
        alice.post("/api/dm", &to_bob),
    );

    let mut statuses = [one.status, two.status, three.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 200, 201]);
    assert_eq!(one.json()["id"], two.json()["id"]);
    assert_eq!(one.json()["id"], three.json()["id"]);
}

#[rstest]
#[case::nobody(json!({}), 400, "dm_target_required")]
#[case::somebody_who_is_not_there(json!({ "userId": "1" }), 404, "user_not_found")]
#[case::no_id(json!({ "userId": 1 }), 400, "validation_failed")]
#[tokio::test]
async fn a_conversation_needs_somebody(
    #[case] body: Value,
    #[case] status: u16,
    #[case] code: &str,
) {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;

    let refused = alice.post("/api/dm", &body).await;
    let with_oneself = alice.post("/api/dm", &json!({ "userId": alice.id })).await;

    assert_eq!(refused.refusal(), (status, code.to_owned()));
    assert_eq!(with_oneself.refusal(), (400, "cannot_dm_self".to_owned()));
}

#[tokio::test]
async fn a_closed_conversation_comes_back_with_the_next_message() {
    let server = TestServer::start().await;
    let (alice, bob, carol) = three(&server).await;
    let dm = open(&alice, &bob).await;
    open(&bob, &alice).await;
    let (path, messages) = (format!("/api/dm/{dm}"), format!("/api/dm/{dm}/messages"));
    let mut socket = bob.connect().await;

    bob.delete(&path).await.ok();
    assert_eq!(heard(&mut socket).await, ["dm_channel_closed"]);
    assert_eq!(bob.get("/api/dm").await.ok(), json!([]));
    assert_eq!(bob.connect().await.ready["dmChannels"], json!([]));
    assert_eq!(bob.get(&messages).await.ok(), json!([]));

    alice
        .post(&messages, &json!({ "content": "are you there" }))
        .await
        .ok();
    let events = events(&mut socket).await;

    let kinds: Vec<_> = events.iter().map(kind).collect();
    assert_eq!(
        kinds,
        ["dm_typing_stop", "dm_channel_created", "dm_message_created"]
    );
    assert_eq!(
        events[1]["dmChannel"]["lastMessage"]["id"],
        events[2]["message"]["id"]
    );
    assert_eq!(ids(&bob.get("/api/dm").await), [json!(dm)]);
    assert_eq!(
        carol.delete(&path).await.refusal(),
        (403, "not_dm_member".to_owned())
    );
}

#[tokio::test]
async fn conversations_are_listed_by_their_newest_message() {
    let server = TestServer::start().await;
    let (alice, bob, carol) = three(&server).await;
    let with_bob = open(&alice, &bob).await;
    let with_carol = open(&alice, &carol).await;
    change(
        &server,
        format!(
            "UPDATE dm_channels SET created_at = 1; \
             INSERT INTO messages (id, conversation_id, user_id, content, created_at) VALUES (5, {with_bob}, {}, 'x', 2)",
            alice.id
        ),
    )
    .await;

    assert_eq!(
        ids(&alice.get("/api/dm").await),
        [json!(with_bob), json!(with_carol)]
    );
}

#[tokio::test]
async fn a_group_is_shown_to_everybody_in_it_with_who_was_added() {
    let server = TestServer::start().await;
    let (alice, bob, carol) = three(&server).await;
    befriend(&server, &alice, &[&bob, &carol]).await;
    let mut socket = bob.connect().await;

    let answer = alice
        .post(
            "/api/dm/group",
            &json!({ "users": [{ "id": bob.id }, { "id": carol.id }] }),
        )
        .await;

    assert_eq!(answer.status, 201);
    let group = answer.json();
    assert_eq!(
        (&group["ownerId"], &group["lastMessage"]),
        (&json!(alice.id), &Value::Null)
    );
    assert_eq!(group["members"].as_array().unwrap().len(), 3);
    let events = events(&mut socket).await;
    let kinds: Vec<_> = events.iter().map(kind).collect();
    assert_eq!(
        kinds,
        [
            "dm_channel_created",
            "dm_message_created:member_added",
            "dm_message_created:member_added"
        ]
    );
    assert_eq!(events[0]["dmChannel"], group);
    assert_eq!(events[1]["message"]["dmChannelId"], group["id"]);
    assert_eq!(
        system_event(&events[1]).unwrap()["targetDisplayName"],
        "bob"
    );
    assert_eq!(ids(&carol.get("/api/dm").await), [group["id"].clone()]);
}

#[tokio::test]
async fn a_group_is_started_with_friends_own_bots_and_whom_one_talks_to_already() {
    let server = TestServer::start().await;
    let (alice, bob, carol) = three(&server).await;
    let start = async |others: [&str; 2], from: Option<&str>| {
        let users = others.map(|id| json!({ "id": id }));
        alice
            .post(
                "/api/dm/group",
                &json!({ "users": users, "fromDmChannelId": from }),
            )
            .await
    };
    befriend(&server, &carol, &[&alice]).await;
    let with_bob = open(&bob, &alice).await;
    let of_others = open(&bob, &carol).await;

    let stranger = start([&bob.id, &carol.id], None).await;
    assert_eq!(stranger.refusal(), (403, "not_a_friend".to_owned()));
    assert_eq!(stranger.json()["details"]["name"], "bob");
    assert_eq!(
        start([&bob.id, &carol.id], Some(&of_others))
            .await
            .refusal()
            .1,
        "not_a_friend"
    );
    assert_eq!(
        start([&bob.id, &carol.id], Some(&with_bob)).await.status,
        201
    );

    let bot = |id: u64, owner: &str| {
        format!(
            "INSERT INTO users (id, username, password_hash, is_bot, bot_owner_id, created_at) \
             VALUES ({id}, 'bot{id}', '', 1, {owner}, 0);"
        )
    };
    change(&server, bot(11, &alice.id) + &bot(12, &bob.id)).await;
    assert_eq!(start(["11", &carol.id], None).await.status, 201);
    assert_eq!(
        start(["12", &carol.id], None).await.refusal().1,
        "not_a_friend"
    );
}

#[rstest]
#[case::nobody(json!({}), 400, "group_dm_too_few_members")]
#[case::one(json!({ "users": [{ "id": "5" }] }), 400, "group_dm_too_few_members")]
#[case::ten(json!({ "users": vec![json!({ "id": "5" }); 10] }), 400, "group_dm_too_many_members")]
#[case::twice(json!({ "users": [{ "id": "5" }, { "id": "5" }] }), 400, "duplicate_users")]
#[case::not_there(json!({ "users": [{ "id": "5" }, { "id": "6" }] }), 404, "users_not_found")]
#[case::without_an_id(json!({ "users": [{}, {}] }), 400, "validation_failed")]
#[tokio::test]
async fn a_group_that_is_not_all_right_is_refused(
    #[case] body: Value,
    #[case] status: u16,
    #[case] code: &str,
) {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;

    let refused = alice.post("/api/dm/group", &body).await;

    assert_eq!(refused.refusal(), (status, code.to_owned()));
    assert_eq!(alice.get("/api/dm").await.ok(), json!([]));
}

#[tokio::test]
async fn a_group_has_a_name_that_its_owner_gives_it() {
    let server = TestServer::start().await;
    let (alice, bob, carol) = three(&server).await;
    let id = group(&server, &alice, &[&bob, &carol]).await;
    let path = format!("/api/dm/{id}");
    let pair = open(&alice, &bob).await;
    let mut socket = bob.connect().await;

    let named = alice.patch(&path, &json!({ "name": " Us " })).await.ok();
    assert_eq!(
        (&named["name"], &named["icon"]),
        (&json!("Us"), &Value::Null)
    );
    let updated = socket.wait_for("dm_channel_updated").await;
    assert_eq!(updated["name"], "Us");
    let noted = socket.wait_for("dm_message_created").await;
    assert_eq!(
        system_event(&noted).unwrap(),
        json!({ "event": "name_changed", "oldName": null, "newName": "Us" })
    );

    assert_eq!(
        alice.patch(&path, &json!({ "name": "Us" })).await.ok(),
        named
    );
    assert_eq!(alice.patch(&path, &json!({})).await.ok(), named);
    assert_eq!(heard(&mut socket).await, [""; 0]);
    let cleared = alice.patch(&path, &json!({ "name": "" })).await.ok();
    assert_eq!(cleared["name"], Value::Null);

    let name = json!({ "name": "Ours" });
    let long = json!({ "name": "x".repeat(51) });
    let refusals = [
        (alice.patch(&path, &long).await, 400, "group_dm_name_length"),
        (bob.patch(&path, &name).await, 403, "dm_owner_only"),
        (
            alice.patch(&format!("/api/dm/{pair}"), &name).await,
            400,
            "dm_not_group",
        ),
        (alice.patch("/api/dm/1", &name).await, 404, "dm_not_found"),
        (alice.patch("/api/dm/x", &name).await, 404, "dm_not_found"),
    ];
    for (answer, status, code) in refusals {
        assert_eq!(answer.refusal(), (status, code.to_owned()));
    }
}

#[tokio::test]
async fn a_group_has_a_picture_its_owner_uploaded() {
    let server = TestServer::start().await;
    let (alice, bob, carol) = three(&server).await;
    let id = group(&server, &alice, &[&bob, &carol]).await;
    let path = format!("/api/dm/{id}");
    let file = |id: u64, owner: &str, name: &str, kind: &str, size: i64| {
        format!(
            "INSERT INTO attachments (id, uploader_id, filename, original_name, mimetype, size, created_at) \
             VALUES ({id}, {owner}, '{name}', '{name}', '{kind}', {size}, 0);"
        )
    };
    let files = [
        file(1, &alice.id, "one.png", "image/png", 9),
        file(2, &bob.id, "bob.png", "image/png", 9),
        file(3, &alice.id, "text.txt", "text/plain", 9),
        file(4, &alice.id, "large.png", "image/png", 8 * 1024 * 1024 + 1),
    ];
    change(&server, files.concat()).await;
    let choose = async |icon: &str| alice.patch(&path, &json!({ "icon": icon })).await;
    let mut socket = bob.connect().await;

    let chosen = choose("/api/uploads/one.png").await.ok();
    assert_eq!(chosen["icon"], "one.png");
    assert_eq!(
        heard(&mut socket).await,
        ["dm_channel_updated", "dm_message_created:icon_changed"]
    );
    assert_eq!(choose("one.png").await.ok(), chosen);
    assert_eq!(heard(&mut socket).await, [""; 0]);

    let refusals = [
        ("none.png", "attachment_not_found"),
        ("bob.png", "attachment_not_owned"),
        ("text.txt", "icon_not_image"),
        ("large.png", "icon_too_large"),
        ("../one.png", "icon_url_invalid"),
        ("https://a:b@example.com/a.png", "icon_url_invalid"),
    ];
    for (icon, code) in refusals {
        assert_eq!(choose(icon).await.refusal(), (400, code.to_owned()));
    }

    let elsewhere = "https://example.com/a.png";
    assert_eq!(choose(elsewhere).await.ok()["icon"], elsewhere);
    let cleared = alice.patch(&path, &json!({ "icon": null })).await.ok();
    assert_eq!(cleared["icon"], Value::Null);
}

#[tokio::test]
async fn anybody_in_a_group_adds_their_friends() {
    let server = TestServer::start().await;
    let (alice, bob, carol) = three(&server).await;
    let dave = server.person("dave").await;
    let id = group(&server, &alice, &[&bob, &carol]).await;
    let path = format!("/api/dm/{id}/members");
    let add = json!({ "userId": dave.id });

    let refusals = [
        (alice.post(&path, &add).await, 403, "not_a_friend"),
        (dave.post(&path, &add).await, 403, "not_dm_member"),
        (
            alice.post(&path, &json!({})).await,
            400,
            "dm_target_required",
        ),
        (
            alice.post(&path, &json!({ "userId": "1" })).await,
            404,
            "user_not_found",
        ),
        (
            alice.post(&path, &json!({ "userId": bob.id })).await,
            409,
            "already_member",
        ),
    ];
    for (answer, status, code) in refusals {
        assert_eq!(answer.refusal(), (status, code.to_owned()));
    }

    befriend(&server, &dave, &[&bob]).await;
    let (mut old, mut new) = (alice.connect().await, dave.connect().await);
    let answer = bob.post(&path, &add).await;

    assert_eq!(answer.status, 200);
    assert_eq!(answer.json()["members"].as_array().unwrap().len(), 4);
    assert_eq!(
        heard(&mut old).await,
        ["dm_member_added", "dm_message_created:member_added"]
    );
    assert_eq!(
        heard(&mut new).await,
        ["dm_channel_created", "dm_message_created:member_added"]
    );
}

#[tokio::test]
async fn a_group_has_no_room_for_an_eleventh() {
    let server = TestServer::start().await;
    let (alice, bob, carol) = three(&server).await;
    let id = group(&server, &alice, &[&bob, &carol]).await;
    let more: Vec<_> = (21..28)
        .map(|id| {
            format!(
                "INSERT INTO users (id, username, password_hash, created_at) VALUES ({id}, 'p{id}', '', 0);"
            )
        })
        .collect();
    let members = (21..27).map(|user| {
        format!("INSERT INTO dm_members (dm_channel_id, user_id) VALUES ({id}, {user});")
    });
    let friends =
        (26..28).map(|user| format!("INSERT INTO friends VALUES ({}, {user}, 0);", alice.id));
    change(
        &server,
        more.concat() + &members.collect::<String>() + &friends.collect::<String>(),
    )
    .await;
    let path = format!("/api/dm/{id}/members");

    alice.post(&path, &json!({ "userId": "27" })).await.ok();
    change(
        &server,
        format!("INSERT INTO friends VALUES ({}, {}, 0)", carol.id, bob.id),
    )
    .await;
    let dave = server.person("dave").await;
    befriend(&server, &alice, &[&dave]).await;
    let eleventh = alice.post(&path, &json!({ "userId": dave.id })).await;

    assert_eq!(
        eleventh.refusal(),
        (400, "group_dm_too_many_members".to_owned())
    );
}

#[tokio::test]
async fn whoever_is_removed_from_a_group_gets_nothing_more_of_it() {
    let server = TestServer::start().await;
    let (alice, bob, carol) = three(&server).await;
    let id = group(&server, &alice, &[&bob, &carol]).await;
    let (path, messages) = (format!("/api/dm/{id}"), format!("/api/dm/{id}/messages"));
    let own = bob
        .post(&messages, &json!({ "content": "mine" }))
        .await
        .ok();
    let own = format!("/api/dm/messages/{}", own["id"].as_str().unwrap());
    let (mut removed, mut other) = (bob.connect().await, carol.connect().await);

    // Others write while it happens: none of it may arrive after the end.
    let remove = format!("{path}/members/{}", bob.id);
    let say = json!({ "content": "hello" });
    let (gone, ..) = tokio::join!(
        alice.delete(&remove),
        carol.post(&messages, &say),
        carol.post(&messages, &say),
        carol.post(&messages, &say),
    );
    gone.ok();
    alice.post(&messages, &say).await.ok();

    let events = heard(&mut removed).await;
    assert_eq!(events.last().unwrap(), "dm_channel_closed");
    assert!(events.contains(&"dm_message_created:member_removed".to_owned()));
    let events = heard(&mut other).await;
    assert!(events.contains(&"dm_member_removed".to_owned()));
    assert!(!events.contains(&"dm_channel_closed".to_owned()));

    let edit = json!({ "content": "changed" });
    let refused = [
        bob.get(&messages).await,
        bob.post(&messages, &say).await,
        bob.patch(&own, &edit).await,
        bob.delete(&own).await,
        bob.post(&format!("{path}/members"), &json!({ "userId": bob.id }))
            .await,
        bob.delete(&path).await,
    ];
    for answer in refused {
        assert_eq!(answer.refusal(), (403, "not_dm_member".to_owned()));
    }
    assert_eq!(bob.get("/api/dm").await.ok(), json!([]));
    assert_eq!(bob.connect().await.ready["dmChannels"], json!([]));
}

#[tokio::test]
async fn only_the_owner_of_a_group_removes_others() {
    let server = TestServer::start().await;
    let (alice, bob, carol) = three(&server).await;
    let dave = server.person("dave").await;
    let id = group(&server, &alice, &[&bob, &carol]).await;
    let member = |person: &Person| format!("/api/dm/{id}/members/{}", person.id);

    let refusals = [
        (bob.delete(&member(&carol)).await, 403, "dm_owner_only"),
        (
            alice.delete(&member(&alice)).await,
            400,
            "owner_cannot_kick_self",
        ),
        (
            alice.delete(&member(&dave)).await,
            404,
            "target_not_dm_member",
        ),
        (dave.delete(&member(&bob)).await, 403, "not_dm_member"),
    ];
    for (answer, status, code) in refusals {
        assert_eq!(answer.refusal(), (status, code.to_owned()));
    }
}

#[tokio::test]
async fn a_group_goes_on_without_its_owner_and_ends_with_the_last_one() {
    let server = TestServer::start().await;
    let (alice, bob, carol) = three(&server).await;
    let id = group(&server, &alice, &[&bob, &carol]).await;
    let members = format!("/api/dm/{id}/members");
    let mut socket = bob.connect().await;

    alice.delete(&members).await.ok();

    let events = events(&mut socket).await;
    let kinds: Vec<_> = events.iter().map(kind).collect();
    assert_eq!(
        kinds,
        [
            "dm_message_created:member_removed",
            "dm_owner_updated",
            "dm_message_created:owner_changed",
            "dm_member_removed"
        ]
    );
    assert_eq!(events[1]["newOwnerId"], json!(bob.id));
    assert_eq!(system_event(&events[0]).unwrap()["reason"], "leave");
    assert_eq!(
        alice.delete(&members).await.refusal(),
        (403, "not_dm_member".to_owned())
    );

    bob.delete(&members).await.ok();
    carol.delete(&members).await.ok();
    assert_eq!(
        carol.delete(&members).await.refusal(),
        (404, "dm_not_found".to_owned())
    );
    assert_eq!(carol.get("/api/dm").await.ok(), json!([]));
}

#[tokio::test]
async fn a_conversation_of_two_cannot_be_left() {
    let server = TestServer::start().await;
    let (alice, bob, _) = three(&server).await;
    let dm = open(&alice, &bob).await;

    let answer = alice.delete(&format!("/api/dm/{dm}/members")).await;

    assert_eq!(answer.refusal(), (400, "dm_not_group".to_owned()));
}

#[tokio::test]
async fn an_owner_hands_a_group_over() {
    let server = TestServer::start().await;
    let (alice, bob, carol) = three(&server).await;
    let dave = server.person("dave").await;
    let id = group(&server, &alice, &[&bob, &carol]).await;
    let path = format!("/api/dm/{id}/transfer");
    let to = |person: &Person| json!({ "newOwnerId": person.id });

    let refusals = [
        (
            alice.post(&path, &json!({})).await,
            400,
            "new_owner_required",
        ),
        (bob.post(&path, &to(&bob)).await, 403, "dm_owner_only"),
        (alice.post(&path, &to(&alice)).await, 400, "already_owner"),
        (
            alice.post(&path, &to(&dave)).await,
            404,
            "target_not_dm_member",
        ),
    ];
    for (answer, status, code) in refusals {
        assert_eq!(answer.refusal(), (status, code.to_owned()));
    }

    let mut socket = carol.connect().await;
    alice.post(&path, &to(&bob)).await.ok();
    assert_eq!(
        heard(&mut socket).await,
        ["dm_owner_updated", "dm_message_created:owner_changed"]
    );
    let name = json!({ "name": "Ours" });
    let look = format!("/api/dm/{id}");
    assert_eq!(alice.patch(&look, &name).await.refusal().1, "dm_owner_only");
    bob.patch(&look, &name).await.ok();
}

/// A space of somebody, with the code to join it.
async fn space_of(owner: &Person) -> (String, String) {
    let space = owner
        .post(
            "/api/spaces",
            &json!({ "name": "Home", "avatarColor": "mint" }),
        )
        .await
        .ok();
    let text = |field: &str| space[field].as_str().unwrap().to_owned();
    (text("id"), text("inviteCode"))
}

#[tokio::test]
async fn a_friend_is_invited_to_a_space_with_what_it_looks_like() {
    let server = TestServer::start().await;
    let (alice, bob, _) = three(&server).await;
    let (space, code) = space_of(&alice).await;
    let invite = json!({ "target": { "userId": bob.id }, "spaceId": space, "inviteCode": code });

    assert_eq!(
        alice.post("/api/dm/space-invite", &invite).await.refusal(),
        (403, "not_a_friend".to_owned())
    );
    befriend(&server, &bob, &[&alice]).await;
    let mut socket = bob.connect().await;
    let sent = alice.post("/api/dm/space-invite", &invite).await.ok();

    let events = events(&mut socket).await;
    let kinds: Vec<_> = events.iter().map(kind).collect();
    assert_eq!(
        kinds,
        [
            "dm_typing_stop",
            "dm_channel_created",
            "dm_message_created:space_invite"
        ]
    );
    assert_eq!(events[2]["message"], sent["message"]);
    assert_eq!(sent["messageId"], sent["message"]["id"]);
    assert_eq!(sent["dmChannelId"], json!(open(&bob, &alice).await));
    assert_eq!(
        system_event(&events[2]).unwrap(),
        json!({
            "event": "space_invite",
            "spaceId": space,
            "spaceInstanceOrigin": "http://localhost:3000",
            "inviteCode": code,
            "snapshot": {
                "spaceName": "Home",
                "icon": null,
                "avatarColor": "mint",
                "memberCount": 1,
                "description": null,
                "instanceName": "Veyvox"
            }
        })
    );
}

#[tokio::test]
async fn an_invite_that_leads_nowhere_is_refused() {
    let server = TestServer::start().await;
    let (alice, bob, _) = three(&server).await;
    befriend(&server, &alice, &[&bob]).await;
    let (space, code) = space_of(&alice).await;
    let (_, other_code) = space_of(&alice).await;
    let to = |user_id: &str, code: &str, origin: Option<&str>| {
        json!({
            "target": { "userId": user_id },
            "spaceId": space,
            "inviteCode": code,
            "spaceInstanceOrigin": origin
        })
    };

    let refusals = [
        (json!({}), 400, "invalid_body"),
        (
            json!({ "target": {}, "spaceId": space, "inviteCode": code }),
            400,
            "invalid_target",
        ),
        (to("1", &code, None), 404, "user_not_found"),
        (to(&alice.id, &code, None), 400, "cannot_invite_self"),
        (to(&bob.id, "none", None), 403, "invite_invalid"),
        (to(&bob.id, &other_code, None), 403, "invite_invalid"),
        (
            to(&bob.id, &code, Some("https://example.com")),
            403,
            "invite_invalid",
        ),
    ];
    for (body, status, code) in refusals {
        let answer = alice.post("/api/dm/space-invite", &body).await;
        assert_eq!(answer.refusal(), (status, code.to_owned()));
    }
    assert_eq!(alice.get("/api/dm").await.ok(), json!([]));
}

#[tokio::test]
async fn a_group_everybody_left_is_deleted_after_a_day() {
    let server = TestServer::start().await;
    let (alice, bob, carol) = three(&server).await;
    let left = group(&server, &alice, &[&bob, &carol]).await;
    let recent = {
        let users = json!({ "users": [{ "id": bob.id }, { "id": carol.id }] });
        alice.post("/api/dm/group", &users).await.ok()["id"].clone()
    };
    for id in [left.as_str(), recent.as_str().unwrap()] {
        for person in [&alice, &bob, &carol] {
            person.delete(&format!("/api/dm/{id}/members")).await.ok();
        }
    }
    change(
        &server,
        format!("UPDATE dm_channels SET deleted_at = 1 WHERE id = {left}"),
    )
    .await;

    server.app.delete_empty_groups().await.unwrap();

    let groups = number(&server, "SELECT count(*) FROM dm_channels").await;
    let with_messages = "SELECT count(DISTINCT conversation_id) FROM messages";
    assert_eq!((groups, number(&server, with_messages).await), (1, 1));
}
