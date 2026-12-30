//! What admins do with accounts and invites.

use rstest::rstest;
use serde_json::{Value, json};
use veyvox_store::StoreError;

use crate::common::{Answer, Person, TestServer, request};

async fn started() -> (TestServer, Person, Person) {
    let server = TestServer::start().await;
    let (admin, other) = (server.person("alice").await, server.person("bob").await);
    (server, admin, other)
}

async fn sql(server: &TestServer, sql: String) {
    let write = server
        .app
        .store
        .write(move |write| write.execute_batch(&sql).map_err(StoreError::from));
    write.await.unwrap();
}

async fn send(person: &Person, method: &str, path: &str) -> Answer {
    let body = (method != "GET").then(|| json!({ "name": "x", "isAdmin": true }));
    request(
        person.address,
        method,
        path,
        Some(&person.token),
        body.as_ref(),
    )
    .await
}

#[rstest]
#[case("GET", "/api/admin/users")]
#[case("PATCH", "/api/admin/users/1/role")]
#[case("POST", "/api/admin/users/1/reset-password")]
#[case("DELETE", "/api/admin/users/1")]
#[case("GET", "/api/admin/invites")]
#[case("POST", "/api/admin/invites")]
#[case("PATCH", "/api/admin/invites/1")]
#[case("DELETE", "/api/admin/invites/1")]
#[case("POST", "/api/admin/invites/1/revoke")]
#[case("POST", "/api/admin/invites/1/reinstate")]
#[case("GET", "/api/admin/invites/1/redemptions")]
#[case("GET", "/api/admin/instance/update-status")]
#[tokio::test]
async fn nobody_but_admins_gets_in(#[case] method: &str, #[case] path: &str) {
    let (_server, _, other) = started().await;

    let refused = send(&other, method, path).await;
    assert_eq!(refused.refusal(), (403, "forbidden".to_owned()));

    let stranger = Person {
        token: "wrong".to_owned(),
        ..other
    };
    assert_eq!(send(&stranger, method, path).await.status, 401);
}

/// The names on a page of accounts.
async fn names(admin: &Person, query: &str) -> Vec<String> {
    let page = admin.get(&format!("/api/admin/users?{query}")).await.ok();
    let users = page["users"].as_array().unwrap();
    users
        .iter()
        .map(|user| user["username"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn an_account_is_listed_with_what_admins_need() {
    let (_server, admin, other) = started().await;

    let page = admin.get("/api/admin/users?q=BOB").await.ok();

    let created_at = page["users"][0]["createdAt"].clone();
    assert!(created_at.is_i64());
    assert_eq!(
        page,
        json!({
            "users": [{
                "id": other.id, "username": "bob", "displayName": null, "avatar": null,
                "avatarColor": page["users"][0]["avatarColor"], "status": "offline", "isAdmin": false,
                "isBot": false, "isDeleted": false, "createdAt": created_at,
            }],
            "total": 1, "page": 1, "pageSize": 50,
        })
    );
}

#[tokio::test]
async fn accounts_are_filtered_and_sorted() {
    let (server, admin, _) = started().await;
    let (carol, dave) = (server.person("carol").await, server.person("dave_").await);
    sql(
        &server,
        format!(
            "UPDATE users SET created_at = 1000 * unixepoch('2026-01-01') + id % 100; \
             UPDATE users SET created_at = 1000 * unixepoch('2026-01-03 23:59:59') WHERE id = {}; \
             UPDATE users SET is_bot = 1 WHERE id = {}",
            carol.id, dave.id
        ),
    )
    .await;

    assert_eq!(
        names(&admin, "sort=az").await,
        ["alice", "bob", "carol", "dave_"]
    );
    assert_eq!(
        names(&admin, "sort=za&pageSize=2").await,
        ["dave_", "carol"]
    );
    assert_eq!(names(&admin, "sort=az&pageSize=3&page=2").await, ["dave_"]);
    assert_eq!(names(&admin, "pageSize=1").await, ["carol"]);
    assert_eq!(names(&admin, "role=admin").await, ["alice"]);
    assert_eq!(names(&admin, "role=bot").await, ["dave_"]);
    assert_eq!(names(&admin, "role=non-admin&sort=az").await.len(), 3);
    assert_eq!(names(&admin, "joinedAfter=2026-01-02").await, ["carol"]);
    assert_eq!(names(&admin, "joinedBefore=2026-01-02").await.len(), 3);
    assert_eq!(names(&admin, "joinedBefore=2026-01-03").await.len(), 4);
    assert_eq!(names(&admin, "joinedAfter=soon&page=none").await.len(), 4);
    assert_eq!(names(&admin, "q=_").await, ["dave_"]);
    assert_eq!(names(&admin, "q=%25").await, [""; 0]);
}

#[tokio::test]
async fn a_new_admin_learns_that_they_may_do_everything_now() {
    let (server, admin, other) = started().await;
    let space = admin
        .post("/api/spaces", &json!({ "name": "Home" }))
        .await
        .ok();
    server.join(&other, space["id"].as_str().unwrap()).await;
    let mut socket = other.connect().await;

    let path = format!("/api/admin/users/{}/role", other.id);
    let changed = admin.patch(&path, &json!({ "isAdmin": true })).await.ok();

    assert_eq!(changed["isAdmin"], true);
    let event = socket.wait_for("user_updated").await;
    assert_eq!(event["user"]["isAdmin"], true);
    let event = socket.wait_for("space_access_changed").await;
    assert_eq!(event["spaceId"], space["id"]);
    other.get("/api/admin/users").await.ok();

    admin.patch(&path, &json!({ "isAdmin": false })).await.ok();
    assert_eq!(other.get("/api/admin/users").await.refusal().0, 403);
}

#[tokio::test]
async fn somebody_always_administers_the_instance() {
    let (server, admin, other) = started().await;
    // A bot that is one cannot open the settings.
    sql(
        &server,
        format!(
            "UPDATE users SET is_admin = 1, is_bot = 1 WHERE id = {}",
            other.id
        ),
    )
    .await;

    let path = format!("/api/admin/users/{}/role", admin.id);
    let refused = admin.patch(&path, &json!({ "isAdmin": false })).await;

    let deleted = admin
        .delete_with(
            "/api/users/@me",
            &json!({ "username": "alice", "password": "password123" }),
        )
        .await;

    for answer in [refused, deleted] {
        assert_eq!(
            answer.refusal(),
            (400, "last_admin_cannot_be_demoted".to_owned())
        );
    }
}

#[tokio::test]
async fn a_reset_password_ends_what_the_old_one_started() {
    let (server, admin, other) = started().await;
    let mut socket = other.connect().await;

    let path = format!("/api/admin/users/{}/reset-password", other.id);
    let answer = admin.post(&path, &json!({})).await.ok();

    while socket.next().await.is_some() {}
    assert_eq!(other.get("/api/users/@me").await.status, 401);
    let password = &answer["temporaryPassword"];
    let sign_in = json!({ "username": "bob", "password": password });
    request(
        server.address,
        "POST",
        "/api/auth/login",
        None,
        Some(&sign_in),
    )
    .await
    .ok();
}

#[tokio::test]
async fn a_deleted_account_is_only_listed_on_demand_and_stays_as_it_is() {
    let (_server, admin, other) = started().await;
    let path = format!("/api/admin/users/{}", other.id);

    let deleted = admin.delete(&path).await.ok();

    assert_eq!(deleted, json!({ "success": true }));
    assert_eq!(names(&admin, "").await, ["alice"]);
    assert_eq!(
        names(&admin, "showDeleted=true&sort=oldest").await,
        ["alice", "Deleted User"]
    );
    assert_eq!(other.get("/api/users/@me").await.status, 401);

    let again = admin.delete(&path).await.refusal();
    assert_eq!(again, (400, "user_already_deleted".to_owned()));
    let role = admin
        .patch(&format!("{path}/role"), &json!({ "isAdmin": true }))
        .await;
    assert_eq!(role.refusal(), (400, "deleted_user_role_change".to_owned()));
    let reset = admin
        .post(&format!("{path}/reset-password"), &json!({}))
        .await;
    assert_eq!(
        reset.refusal(),
        (400, "deleted_user_password_reset".to_owned())
    );
}

#[tokio::test]
async fn whoever_owns_a_space_is_not_deleted() {
    let (_server, admin, other) = started().await;
    let space = other
        .post("/api/spaces", &json!({ "name": "Home" }))
        .await
        .ok();

    let refused = admin
        .delete(&format!("/api/admin/users/{}", other.id))
        .await;

    assert_eq!(refused.refusal(), (400, "user_owns_spaces".to_owned()));
    assert_eq!(
        refused.json()["details"]["ownedSpaces"],
        json!([{ "id": space["id"], "name": "Home" }])
    );
}

#[tokio::test]
async fn an_account_that_cannot_be_is_refused() {
    let (_server, admin, _) = started().await;

    let own = admin
        .delete(&format!("/api/admin/users/{}", admin.id))
        .await;
    assert_eq!(own.refusal(), (400, "admin_cannot_delete_self".to_owned()));

    for id in ["1", "nobody"] {
        let path = format!("/api/admin/users/{id}");
        let not_found = (404, "user_not_found".to_owned());
        let role = json!({ "isAdmin": true });
        let (delete, change, reset) = (
            admin.delete(&path).await,
            admin.patch(&format!("{path}/role"), &role).await,
            admin
                .post(&format!("{path}/reset-password"), &json!({}))
                .await,
        );
        assert_eq!(delete.refusal(), not_found);
        assert_eq!(change.refusal(), not_found);
        assert_eq!(reset.refusal(), not_found);
    }
}

/// An invite that `body` describes.
async fn invite(admin: &Person, body: Value) -> Value {
    let answer = admin.post("/api/admin/invites", &body).await;
    assert_eq!(answer.status, 201);
    answer.json()
}

async fn sign_up_with(server: &TestServer, name: &str, invite: &Value) -> Answer {
    let body = json!({
        "username": name, "password": "password123", "inviteToken": invite["token"],
        "acceptedTerms": { "veyvox": 1 },
    });
    request(
        server.address,
        "POST",
        "/api/auth/register",
        None,
        Some(&body),
    )
    .await
}

async fn close_registration(admin: &Person) {
    admin
        .patch(
            "/api/settings/instance",
            &json!({ "registrationOpen": false }),
        )
        .await
        .ok();
}

fn path_of(invite: &Value) -> String {
    format!("/api/admin/invites/{}", invite["id"].as_str().unwrap())
}

#[tokio::test]
async fn an_invite_lets_somebody_in_and_remembers_who() {
    let server = TestServer::start_with(|config| {
        config.settings.public_origin = "https://example.com".to_owned();
    })
    .await;
    let admin = server.person("alice").await;
    close_registration(&admin).await;

    let created = invite(
        &admin,
        json!({ "name": " Friends ", "maxUses": 1, "expiresAt": null }),
    )
    .await;
    let token = created["token"].as_str().unwrap();
    assert_eq!(
        created,
        json!({
            "id": created["id"], "token": token, "name": "Friends", "status": "active", "maxUses": 1,
            "usedCount": 0, "expiresAt": null, "revokedAt": null, "createdBy": admin.id,
            "createdByUsername": "alice", "createdAt": created["createdAt"], "lastRedeemedAt": null,
            "url": format!("https://example.com/register?invite={token}"),
        })
    );
    let bob = sign_up_with(&server, "bob", &created).await.ok();
    let late = sign_up_with(&server, "carol", &created).await;
    assert_eq!(late.refusal().0, 403);

    let active = admin.get("/api/admin/invites").await.ok();
    assert_eq!(active, json!({ "invites": [] }));
    let archived = admin.get("/api/admin/invites?status=archived").await.ok();
    assert_eq!(archived["invites"][0]["status"], "exhausted");
    assert_eq!(archived["invites"][0]["usedCount"], 1);
    assert!(archived["invites"][0]["lastRedeemedAt"].is_i64());

    let bob_id = bob["user"]["id"].as_str().unwrap();
    admin
        .delete(&format!("/api/admin/users/{bob_id}"))
        .await
        .ok();
    let list = admin
        .get(&format!("{}/redemptions", path_of(&created)))
        .await
        .ok();
    let redemption = &list["redemptions"][0];
    assert_eq!(redemption["userId"], bob_id);
    assert_eq!(redemption["registrantUsername"], "bob");
    assert_eq!(redemption["currentUsername"], "Deleted User");
    assert_eq!(redemption["isDeleted"], true);
}

#[tokio::test]
async fn an_invite_can_be_changed_and_ended() {
    let (_server, admin, _) = started().await;
    let created = invite(&admin, json!({ "name": "Friends" })).await;
    let path = path_of(&created);

    let same = admin.patch(&path, &json!({})).await.ok();
    assert_eq!(same, created);

    let changed = admin
        .patch(&path, &json!({ "name": "Family", "maxUses": 3 }))
        .await
        .ok();
    assert_eq!(changed["name"], "Family");
    assert_eq!(changed["maxUses"], 3);

    let ended = admin.patch(&path, &json!({ "expiresAt": 1 })).await.ok();
    assert_eq!(ended["status"], "expired");
}

#[tokio::test]
async fn a_revoked_invite_comes_back_with_another_link() {
    let (server, admin, _) = started().await;
    close_registration(&admin).await;
    let old = invite(&admin, json!({ "name": "Friends" })).await;
    let path = path_of(&old);

    let revoked = admin.post(&format!("{path}/revoke"), &json!({})).await.ok();
    assert_eq!(revoked["invite"]["status"], "revoked");
    assert_eq!(sign_up_with(&server, "carol", &old).await.status, 403);
    for (method, path) in [("PATCH", path.clone()), ("POST", format!("{path}/revoke"))] {
        let refused = send(&admin, method, &path).await;
        assert_eq!(refused.refusal(), (409, "invite_revoked".to_owned()));
    }

    let back = admin
        .post(&format!("{path}/reinstate"), &json!({}))
        .await
        .ok();
    assert_eq!(back["tokenRotated"], true);
    assert_eq!(back["invite"]["status"], "active");
    assert_eq!(sign_up_with(&server, "carol", &old).await.status, 403);
    sign_up_with(&server, "carol", &back["invite"]).await.ok();

    let again = admin.post(&format!("{path}/reinstate"), &json!({})).await;
    assert_eq!(again.refusal(), (409, "invite_active".to_owned()));
}

#[tokio::test]
async fn a_used_up_invite_keeps_its_link_when_it_allows_more() {
    let (server, admin, _) = started().await;
    close_registration(&admin).await;
    let created = invite(&admin, json!({ "name": "Friends", "maxUses": 1 })).await;
    sign_up_with(&server, "carol", &created).await.ok();
    let path = format!("{}/reinstate", path_of(&created));

    let unchanged = admin.post(&path, &json!({})).await;
    assert_eq!(
        unchanged.refusal(),
        (400, "invite_still_unusable".to_owned())
    );

    let back = admin.post(&path, &json!({ "maxUses": 2 })).await.ok();
    assert_eq!(back["tokenRotated"], false);
    assert_eq!(back["invite"]["token"], created["token"]);
    assert_eq!(back["invite"]["status"], "active");

    let fewer = admin
        .patch(&path_of(&created), &json!({ "maxUses": 0 }))
        .await;
    assert_eq!(fewer.refusal(), (400, "invite_uses_too_few".to_owned()));
}

#[rstest]
#[case::no_name(json!({ "name": "  " }), "invite_name_length")]
#[case::a_long_name(json!({ "name": "n".repeat(65) }), "invite_name_length")]
#[case::no_use(json!({ "name": "x", "maxUses": 0 }), "invite_uses_too_few")]
#[case::already_over(json!({ "name": "x", "expiresAt": 1 }), "invite_expiry_past")]
#[case::half_a_use(json!({ "name": "x", "maxUses": 1.5 }), "validation_failed")]
#[tokio::test]
async fn an_invite_that_makes_no_sense_is_not_made(#[case] body: Value, #[case] code: &str) {
    let (_server, admin, _) = started().await;

    let refused = admin.post("/api/admin/invites", &body).await;

    assert_eq!(refused.refusal(), (400, code.to_owned()));
    let invites = admin.get("/api/admin/invites").await.ok();
    assert_eq!(invites, json!({ "invites": [] }));
}

#[tokio::test]
async fn a_deleted_invite_is_gone() {
    let (_server, admin, _) = started().await;
    let created = invite(&admin, json!({ "name": "Friends" })).await;
    let path = path_of(&created);

    admin.delete(&path).await.ok();

    for (method, path) in [
        ("DELETE", path.clone()),
        ("PATCH", path.clone()),
        ("POST", format!("{path}/revoke")),
        ("POST", format!("{path}/reinstate")),
    ] {
        let refused = send(&admin, method, &path).await;
        assert_eq!(refused.refusal(), (404, "invite_not_found".to_owned()));
    }
}
