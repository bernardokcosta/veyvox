//! Bots: making them, changing them, and taking them into spaces.

use rstest::rstest;
use serde_json::{Value, json};
use veyvox_domain::permissions::Permissions;

use crate::{
    common::{Answer, Person, TestServer},
    place::{Place, heard, id_of, types},
    users::{is_deleted, upload},
};

const ASKED: Permissions = Permissions::SEND_MESSAGES.union(Permissions::KICK_MEMBERS);

/// Makes a bot, which is then somebody like everybody else.
pub async fn bot(owner: &Person, name: &str) -> Person {
    let made = owner.post("/api/bots", &json!({ "name": name })).await.ok();
    Person {
        address: owner.address,
        id: id_of(&made["bot"]),
        token: made["token"].as_str().unwrap().to_owned(),
    }
}

/// The path of a bot and what follows.
pub fn path(bot: &Person, rest: &str) -> String {
    format!("/api/bots/{}{rest}", bot.id)
}

/// A bot of Bob, who manages nothing, that asks for [`ASKED`].
async fn asking_bot(place: &Place) -> Person {
    let radio = bot(&place.bob, "radio").await;
    place
        .bob
        .patch(&path(&radio, ""), &json!({ "requestedPermissions": ASKED }))
        .await
        .ok();
    radio
}

pub async fn add(
    place: &Place,
    person: &Person,
    bot: &Person,
    permissions: Option<&str>,
) -> Answer {
    let mut request = json!({ "spaceId": place.id });
    if let Some(permissions) = permissions {
        request["permissions"] = json!(permissions);
    }
    person.post(&path(bot, "/spaces"), &request).await
}

/// The role a bot has of its own.
async fn managed_role(place: &Place, bot: &Person) -> Option<Value> {
    let space = place
        .owner
        .get(&format!("/api/spaces/{}", place.id))
        .await
        .ok();
    let roles = space["roles"].as_array().unwrap();
    roles
        .iter()
        .find(|role| role["managedBotId"] == bot.id)
        .cloned()
}

#[tokio::test]
async fn a_new_bot_belongs_to_whoever_made_it_and_signs_in_with_its_token() {
    let server = TestServer::start().await;
    let (alice, bob) = (server.person("alice").await, server.person("bob").await);

    let made = alice
        .post("/api/bots", &json!({ "name": "  Radio_1 " }))
        .await;
    assert_eq!(made.status, 201);
    let made = made.json();
    let radio = &made["bot"];
    assert_eq!(
        (&radio["username"], &radio["displayName"]),
        (&json!("radio_1"), &json!("radio_1"))
    );
    assert_eq!(
        (&radio["avatar"], &radio["bio"], &radio["activity"]),
        (&Value::Null, &Value::Null, &Value::Null)
    );
    assert_eq!(radio["requestedPermissions"], "0");
    assert!(radio["avatarColor"].is_string() && radio["createdAt"].is_i64());
    assert!(made["token"].as_str().unwrap().starts_with("bsb_"));

    let as_bot = Person {
        address: server.address,
        id: id_of(radio),
        token: made["token"].as_str().unwrap().to_owned(),
    };
    let own = as_bot.get("/api/users/@me").await.ok();
    assert_eq!((&own["id"], &own["isBot"]), (&radio["id"], &json!(true)));

    let list = |person: Person| async move { person.get("/api/bots").await.ok()["bots"].clone() };
    assert_eq!(list(alice).await, json!([radio]));
    assert_eq!(list(bob).await, json!([]));
}

#[rstest]
#[case::short("ab")]
#[case::long("abcdefghijklmnopqrstuvwxyz0123456")]
#[case::other_characters("rádio")]
#[case::a_space("my bot")]
#[tokio::test]
async fn a_bot_needs_a_name_of_its_kind(#[case] name: &str) {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;

    let refused = alice.post("/api/bots", &json!({ "name": name })).await;

    assert_eq!(refused.refusal(), (400, "bot_name_invalid".to_owned()));
    assert_eq!(refused.json()["details"], json!({ "min": 3, "max": 32 }));
}

#[tokio::test]
async fn a_name_is_taken_once_and_a_person_has_ten_bots() {
    let place = Place::new(Permissions::empty()).await;
    let create = |name: &'static str| {
        let alice = place.owner.clone();
        async move { alice.post("/api/bots", &json!({ "name": name })).await }
    };

    assert_eq!(
        create("MALLORY").await.refusal(),
        (409, "username_taken".to_owned())
    );

    for number in 0..10 {
        place
            .sql(format!(
                "INSERT INTO users (id, username, password_hash, is_bot, bot_owner_id, created_at) \
                 VALUES ({}, 'bot{number}', '!bot', 1, {}, 0)",
                1000 + number,
                place.owner.id
            ))
            .await;
    }
    let refused = create("eleventh").await;
    assert_eq!(refused.refusal(), (400, "bot_limit_reached".to_owned()));
    assert_eq!(refused.json()["details"], json!({ "max": 10 }));
}

#[tokio::test]
async fn somebody_makes_five_bots_in_a_while() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    for number in 0..5 {
        bot(&alice, &format!("bot{number}")).await;
    }

    let refused = alice.post("/api/bots", &json!({ "name": "sixth" })).await;

    assert_eq!(refused.refusal(), (429, "rate_limited".to_owned()));
}

#[tokio::test]
async fn a_bot_manages_no_bots_and_nobody_those_of_others() {
    let place = Place::new(Permissions::empty()).await;
    let radio = bot(&place.owner, "radio").await;

    for (person, expected) in [
        (&radio, (403, "bots_native_only")),
        (&place.bob, (404, "bot_not_found")),
    ] {
        let expected = (expected.0, expected.1.to_owned());
        for answer in [
            person
                .patch(&path(&radio, ""), &json!({ "bio": "x" }))
                .await,
            person.get(&path(&radio, "/spaces")).await,
            person.get(&path(&radio, "/tokens")).await,
            person.post(&path(&radio, "/tokens"), &json!({})).await,
            person.post(&path(&radio, "/token"), &json!({})).await,
            person.delete(&path(&radio, "/tokens/abc")).await,
            person.delete(&path(&radio, "")).await,
        ] {
            assert_eq!(answer.refusal(), expected);
        }
    }
    for answer in [
        radio.get("/api/bots").await,
        radio.post("/api/bots", &json!({ "name": "child" })).await,
        add(&place, &radio, &radio, None).await,
        radio
            .delete(&path(&radio, &format!("/spaces/{}", place.id)))
            .await,
    ] {
        assert_eq!(answer.refusal(), (403, "bots_native_only".to_owned()));
    }
    assert_eq!(
        place.bob.patch("/api/bots/x", &json!({})).await.refusal(),
        (404, "bot_not_found".to_owned())
    );
}

#[tokio::test]
async fn a_changed_bot_is_shown_to_whoever_knows_it_and_to_itself() {
    let place = Place::new(Permissions::empty()).await;
    let radio = bot(&place.bob, "radio").await;
    add(&place, &place.owner, &radio, None).await.ok();
    let (mut own, mut alice) = (radio.connect().await, place.owner.connect().await);

    let changed = place
        .bob
        .patch(
            &path(&radio, ""),
            &json!({
                "displayName": " Radio One ", "bio": " Plays. ",
                "activity": { "type": "listening", "name": " lofi " },
                "requestedPermissions": "1026",
            }),
        )
        .await
        .ok();

    let changed = &changed["bot"];
    assert_eq!(
        (&changed["displayName"], &changed["bio"]),
        (&json!("Radio One"), &json!("Plays."))
    );
    assert_eq!(
        changed["activity"],
        json!({ "type": "listening", "name": "lofi" })
    );
    assert_eq!(changed["requestedPermissions"], "1026");
    let seen = alice.wait_for("user_updated").await;
    assert_eq!(seen["user"]["displayName"], "Radio One");
    assert!(seen["user"].get("showActivity").is_none());
    let shown = alice.wait_for("presence_update").await;
    assert_eq!(
        shown["activities"],
        json!([{ "type": "listening", "name": "lofi" }])
    );
    assert_eq!(
        own.wait_for("user_updated").await["user"]["showActivity"],
        true
    );
}

#[rstest]
#[case(json!({}), "no_fields_to_update")]
#[case(json!({ "displayName": " " }), "display_name_empty")]
#[case(json!({ "displayName": null }), "display_name_empty")]
#[case(json!({ "displayName": "x".repeat(33) }), "display_name_too_long")]
#[case(json!({ "bio": "x".repeat(191) }), "bio_too_long")]
#[case(json!({ "activity": { "type": "streaming", "name": "x" } }), "bot_activity_invalid")]
#[case(json!({ "requestedPermissions": "0x10" }), "bot_permissions_invalid")]
#[case(json!({ "requestedPermissions": "1099511627776" }), "bot_permissions_invalid")]
#[case(json!({ "bio": "new", "avatar": "../x.png" }), "avatar_url_invalid")]
#[case::of_another_server(json!({ "avatar": "https://example.com/x.png" }), "avatar_url_invalid")]
#[tokio::test]
async fn a_wrong_value_changes_nothing(#[case] change: Value, #[case] code: &str) {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let radio = bot(&alice, "radio").await;
    let before = alice.get("/api/bots").await.ok();

    let refused = alice.patch(&path(&radio, ""), &change).await;

    assert_eq!(refused.refusal(), (400, code.to_owned()));
    assert_eq!(alice.get("/api/bots").await.ok(), before);
}

#[tokio::test]
async fn about_activity_and_permissions_can_be_cleared() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let radio = bot(&alice, "radio").await;
    let change = |change: Value| {
        let (alice, path) = (alice.clone(), path(&radio, ""));
        async move { alice.patch(&path, &change).await.ok()["bot"].clone() }
    };
    change(json!({ "bio": "x", "activity": { "type": "custom", "name": "x" }, "requestedPermissions": "2" })).await;

    let cleared =
        change(json!({ "bio": " ", "activity": null, "requestedPermissions": "0" })).await;

    assert_eq!(
        (
            &cleared["bio"],
            &cleared["activity"],
            &cleared["requestedPermissions"]
        ),
        (&Value::Null, &Value::Null, &json!("0"))
    );
}

#[tokio::test]
async fn what_a_bot_shows_stays_until_its_owner_chooses_something_else() {
    let place = Place::new(Permissions::empty()).await;
    let radio = bot(&place.bob, "radio").await;
    add(&place, &place.owner, &radio, None).await.ok();
    let mut own = radio.connect().await;
    own.send(&json!({ "type": "activity_update", "activities": [{ "type": "playing", "name": "chess" }] }))
        .await;
    own.drain().await;
    let mut alice = place.owner.connect().await;

    place
        .bob
        .patch(&path(&radio, ""), &json!({ "bio": "new" }))
        .await
        .ok();
    assert_eq!(types(&heard(&mut alice).await), ["user_updated"]);

    place
        .bob
        .patch(
            &path(&radio, ""),
            &json!({ "activity": { "type": "custom", "name": "/help" } }),
        )
        .await
        .ok();
    let shown = alice.wait_for("presence_update").await;
    assert_eq!(
        shown["activities"],
        json!([{ "type": "custom", "name": "/help" }])
    );
}

#[tokio::test]
async fn the_picture_of_a_bot_is_an_upload_of_its_owner() {
    let server = TestServer::start().await;
    let (alice, bob) = (server.person("alice").await, server.person("bob").await);
    let radio = bot(&alice, "radio").await;
    upload(&server, &alice, "mine.png").await;
    upload(&server, &bob, "theirs.png").await;
    let set = |avatar: Value| {
        let (alice, path) = (alice.clone(), path(&radio, ""));
        async move { alice.patch(&path, &json!({ "avatar": avatar })).await }
    };

    assert_eq!(
        set(json!("theirs.png")).await.refusal(),
        (400, "avatar_url_invalid".to_owned())
    );
    assert_eq!(
        set(json!("mine.png")).await.ok()["bot"]["avatar"],
        "mine.png"
    );
    assert_eq!(
        set(json!("mine.png")).await.ok()["bot"]["avatar"],
        "mine.png"
    );
    assert_eq!(set(Value::Null).await.ok()["bot"]["avatar"], Value::Null);
    assert!(is_deleted(&server, "mine.png").await);
}

#[tokio::test]
async fn bots_are_found_by_a_part_of_their_name() {
    let place = Place::new(Permissions::empty()).await;
    for name in ["echo_bot", "echobot", "radio"] {
        bot(&place.owner, name).await;
    }
    let search = |text: &'static str| {
        let bob = place.bob.clone();
        async move {
            let found = bob.get(&format!("/api/bots/search?q={text}")).await.ok();
            let bots = found["bots"].as_array().unwrap().clone();
            bots.iter()
                .map(|bot| bot["username"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        }
    };

    assert_eq!(search("ECHO").await, ["echo_bot", "echobot"]);
    assert_eq!(search("o_b").await, ["echo_bot"]);
    assert_eq!(search("%25%25").await, Vec::<String>::new());
    assert_eq!(search("e").await, Vec::<String>::new());
    assert_eq!(search("mallory").await, Vec::<String>::new());
    assert_eq!(
        place.bob.get("/api/bots/search").await.ok(),
        json!({ "bots": [] })
    );
}

#[tokio::test]
async fn a_found_bot_names_its_owner_only_if_they_want_to_be_found() {
    let place = Place::new(Permissions::empty()).await;
    let radio = bot(&place.owner, "radio").await;
    let owner = || async {
        place.bob.get("/api/bots/search?q=radio").await.ok()["bots"][0]["ownerUsername"].clone()
    };

    place
        .owner
        .patch("/api/users/@me", &json!({ "discoverable": true }))
        .await
        .ok();
    assert_eq!(owner().await, "alice");
    place
        .owner
        .patch("/api/users/@me", &json!({ "discoverable": false }))
        .await
        .ok();
    assert_eq!(owner().await, Value::Null);

    place
        .sql(format!(
            "UPDATE users SET discoverable = 0 WHERE id = {}",
            radio.id
        ))
        .await;
    assert_eq!(
        place.bob.get("/api/bots/search?q=radio").await.ok(),
        json!({ "bots": [] })
    );
}

#[tokio::test]
async fn an_added_bot_gets_a_role_for_what_it_asked_for() {
    let place = Place::new(Permissions::empty()).await;
    let radio = asking_bot(&place).await;
    let mut bob = place.bob.connect().await;

    add(&place, &place.owner, &radio, None).await.ok();

    let role = managed_role(&place, &radio).await.unwrap();
    assert_eq!(
        (&role["name"], &role["position"]),
        (&json!("radio"), &json!(1))
    );
    assert_eq!(role["permissions"], ASKED.to_string());
    let events = heard(&mut bob).await;
    assert_eq!(types(&events), ["member_joined", "space_access_changed"]);
    assert_eq!(events[0]["member"]["user"]["isBot"], true);
}

#[tokio::test]
async fn a_manager_gives_a_bot_only_what_it_asks_for_and_they_have() {
    let place = Place::new(Permissions::MANAGE_SPACE).await;
    let radio = asking_bot(&place).await;
    let try_with = |permissions: Permissions| {
        let permissions = permissions.to_string();
        let (place, radio) = (&place, &radio);
        async move { add(place, &place.moderator, radio, Some(&permissions)).await }
    };

    assert_eq!(
        try_with(Permissions::VIEW_CHANNEL).await.refusal(),
        (400, "bot_permissions_not_requested".to_owned())
    );
    assert_eq!(
        try_with(ASKED).await.refusal(),
        (403, "cannot_grant_unowned_permissions".to_owned())
    );
    assert_eq!(
        add(&place, &place.moderator, &radio, Some("04"))
            .await
            .refusal(),
        (400, "permissions_invalid".to_owned())
    );

    add(&place, &place.moderator, &radio, None).await.ok();
    assert_eq!(
        managed_role(&place, &radio).await.unwrap()["permissions"],
        Permissions::SEND_MESSAGES.to_string()
    );
}

#[tokio::test]
async fn a_bot_that_is_given_nothing_has_no_role() {
    let place = Place::new(Permissions::empty()).await;
    let radio = asking_bot(&place).await;

    add(&place, &place.owner, &radio, Some("0")).await.ok();

    assert_eq!(managed_role(&place, &radio).await, None);
}

#[tokio::test]
async fn adding_a_bot_is_refused_without_a_space_a_permission_or_a_bot() {
    let place = Place::new(Permissions::MANAGE_ROLES).await;
    let radio = bot(&place.bob, "radio").await;
    let spaces = path(&radio, "/spaces");

    let nowhere = place.owner.post(&spaces, &json!({})).await;
    assert_eq!(nowhere.refusal(), (400, "validation_failed".to_owned()));
    assert_eq!(
        nowhere.json()["details"],
        json!({ "field": "spaceId", "reason": "is required" })
    );
    assert_eq!(
        place
            .owner
            .post(&spaces, &json!({ "spaceId": "1" }))
            .await
            .refusal(),
        (404, "space_not_found".to_owned())
    );
    assert_eq!(
        add(&place, &place.moderator, &radio, None).await.refusal(),
        (403, "missing_permission".to_owned())
    );
    assert_eq!(
        add(&place, &place.owner, &place.admin, None)
            .await
            .refusal(),
        (404, "bot_not_found".to_owned())
    );

    add(&place, &place.owner, &radio, None).await.ok();
    assert_eq!(
        add(&place, &place.owner, &radio, None).await.refusal(),
        (409, "already_member".to_owned())
    );
    place
        .owner
        .post(
            &format!("/api/spaces/{}/bans", place.id),
            &json!({ "userId": radio.id }),
        )
        .await
        .ok();
    assert_eq!(
        add(&place, &place.owner, &radio, None).await.refusal(),
        (403, "user_banned".to_owned())
    );
}

#[tokio::test]
async fn an_owner_sees_where_a_bot_can_go_and_where_it_is() {
    let place = Place::new(Permissions::empty()).await;
    let radio = bot(&place.bob, "radio").await;
    let own = id_of(
        &place
            .bob
            .post("/api/spaces", &json!({ "name": "Own" }))
            .await
            .ok(),
    );
    let spaces = || async { place.bob.get(&path(&radio, "/spaces")).await.ok() };
    let own = json!({ "id": own, "name": "Own", "icon": null, "botIsMember": false });

    assert_eq!(spaces().await, json!({ "spaces": [own] }));

    add(&place, &place.owner, &radio, None).await.ok();
    let here = json!({ "id": place.id, "name": "Here", "icon": null, "botIsMember": true });
    assert_eq!(spaces().await, json!({ "spaces": [own, here] }));
}

#[tokio::test]
async fn its_owner_or_a_manager_takes_a_bot_out_of_a_space() {
    let place = Place::new(Permissions::MANAGE_SPACE).await;
    let radio = asking_bot(&place).await;
    let out = path(&radio, &format!("/spaces/{}", place.id));
    place
        .sql(format!(
            "DELETE FROM space_members WHERE user_id = {}",
            radio.id
        ))
        .await;
    assert_eq!(
        place.bob.delete(&out).await.refusal(),
        (404, "member_not_found".to_owned())
    );

    for person in [&place.bob, &place.moderator] {
        add(&place, &place.owner, &radio, None).await.ok();
        let mut own = radio.connect().await;

        person.delete(&out).await.ok();

        assert_eq!(own.wait_for("member_left").await["userId"], radio.id);
        assert_eq!(managed_role(&place, &radio).await, None);
        place.write(&place.owner, &place.text, "unheard").await;
        assert_eq!(heard(&mut own).await, Vec::<Value>::new());
        own.cut();
    }

    add(&place, &place.owner, &radio, None).await.ok();
    let carol = place.server.person("carol").await;
    assert_eq!(
        carol.delete(&out).await.refusal(),
        (403, "missing_permission".to_owned())
    );
    assert_eq!(
        place.bob.delete(&path(&radio, "/spaces/1")).await.refusal(),
        (404, "space_not_found".to_owned())
    );
}

#[tokio::test]
async fn the_role_of_a_bot_has_its_name_and_avoids_those_of_others() {
    let place = Place::new(Permissions::empty()).await;
    let radio = asking_bot(&place).await;
    add(&place, &place.owner, &radio, None).await.ok();
    place
        .sql(format!(
            "UPDATE roles SET name = 'Echo' WHERE id = {}",
            place.role
        ))
        .await;
    let mut alice = place.owner.connect().await;

    place
        .bob
        .patch(&path(&radio, ""), &json!({ "displayName": "Echo" }))
        .await
        .ok();

    assert_eq!(
        managed_role(&place, &radio).await.unwrap()["name"],
        "Echo (2)"
    );
    assert_eq!(
        types(&heard(&mut alice).await),
        ["user_updated", "space_access_changed"]
    );
}

#[tokio::test]
async fn a_deleted_bot_leaves_its_spaces_and_cannot_sign_in() {
    let place = Place::new(Permissions::empty()).await;
    let radio = asking_bot(&place).await;
    add(&place, &place.owner, &radio, None).await.ok();
    let mut own = radio.connect().await;

    let deleted = place.bob.delete(&path(&radio, "")).await.ok();

    assert_eq!(deleted, json!({ "success": true }));
    while own.next().await.is_some() {}
    assert_eq!(radio.get("/api/users/@me").await.refusal().0, 401);
    assert_eq!(managed_role(&place, &radio).await, None);
    assert_eq!(place.bob.get("/api/bots").await.ok(), json!({ "bots": [] }));
    assert_eq!(
        place
            .number(format!(
                "SELECT count(*) FROM bot_tokens WHERE bot_id = {}",
                radio.id
            ))
            .await,
        0
    );
    assert_eq!(
        add(&place, &place.owner, &radio, None).await.refusal(),
        (404, "bot_not_found".to_owned())
    );
}
