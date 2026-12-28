//! Spaces: settings, owner, coming in with an invite, and the end of one.

use crate::{
    common::{Person, Socket, TestServer},
    users::{is_deleted, upload},
};
use rstest::rstest;
use serde_json::{Value, json};
use veyvox_domain::permissions::Permissions;
use veyvox_store::StoreError;

/// A space of Alice with Bob and Carol in it. Root administers the instance and is not
/// in the space.
pub struct Home {
    pub server: TestServer,
    pub root: Person,
    pub alice: Person,
    pub bob: Person,
    pub carol: Person,
    pub id: String,
}

impl Home {
    pub async fn start() -> Self {
        let server = TestServer::start().await;
        let root = server.person("root").await;
        let alice = server.person("alice").await;
        let bob = server.person("bob").await;
        let carol = server.person("carol").await;
        let id = space_of(&alice).await;
        server.join(&bob, &id).await;
        server.join(&carol, &id).await;
        Self {
            server,
            root,
            alice,
            bob,
            carol,
            id,
        }
    }

    /// A path of the space, such as `/roles`.
    pub fn path(&self, rest: &str) -> String {
        format!("/api/spaces/{}{rest}", self.id)
    }

    /// Creates a role at the bottom and returns its id.
    pub async fn role(&self, name: &str, permissions: Permissions) -> String {
        let role = self
            .alice
            .post(
                &self.path("/roles"),
                &json!({ "name": name, "permissions": permissions.to_string() }),
            )
            .await
            .ok();
        role["id"].as_str().unwrap().to_owned()
    }

    /// Gives somebody exactly these roles.
    pub async fn assign(&self, person: &Person, roles: &[&String]) {
        self.alice
            .patch(
                &self.path(&format!("/members/{}", person.id)),
                &json!({ "roleIds": roles }),
            )
            .await
            .ok();
    }

    /// Creates a role with these permissions and gives somebody only that.
    pub async fn allow(&self, person: &Person, permissions: Permissions) -> String {
        let role = self.role(&format!("of {}", person.id), permissions).await;
        self.assign(person, &[&role]).await;
        role
    }

    /// The space as somebody gets it.
    pub async fn seen_by(&self, person: &Person) -> Value {
        person.get(&self.path("")).await.ok()
    }

    /// Runs SQL that nothing else can bring about.
    pub async fn sql(&self, sql: String) {
        let done = self
            .server
            .app
            .store
            .write(move |write| write.execute_batch(&sql).map_err(StoreError::from));
        done.await.unwrap();
    }

    /// The first column of the first row.
    pub async fn count(&self, sql: String) -> i64 {
        let count = self.server.app.store.read(move |connection| {
            connection
                .query_row(&sql, [], |row| row.get(0))
                .map_err(StoreError::from)
        });
        count.await.unwrap()
    }
}

async fn space_of(person: &Person) -> String {
    let space = person
        .post("/api/spaces", &json!({ "name": "Home" }))
        .await
        .ok();
    space["id"].as_str().unwrap().to_owned()
}

/// Everything that came until now, but not who is online.
pub async fn told(socket: &mut Socket) -> Vec<Value> {
    let mut events = socket.drain().await;
    events.retain(|event| event["type"] != "presence_update");
    events
}

/// The types of [`told`].
pub async fn kinds(socket: &mut Socket) -> Vec<String> {
    told(socket)
        .await
        .iter()
        .map(|event| event["type"].as_str().unwrap().to_owned())
        .collect()
}

fn channel(space: &Value, kind: &str) -> String {
    let channels = space["channels"].as_array().unwrap();
    let channel = channels.iter().find(|channel| channel["type"] == kind);
    channel.unwrap()["id"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn a_new_space_has_the_pictures_its_owner_uploaded() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let bob = server.person("bob").await;
    upload(&server, &alice, "icon.png").await;
    upload(&server, &alice, "banner.png").await;
    upload(&server, &bob, "other.png").await;

    let space = alice
        .post(
            "/api/spaces",
            &json!({ "name": "Home", "icon": "icon.png", "banner": "banner.png" }),
        )
        .await
        .ok();
    let refused = alice
        .post(
            "/api/spaces",
            &json!({ "name": "Home", "icon": "other.png" }),
        )
        .await;

    assert_eq!(
        (&space["icon"], &space["banner"]),
        (&json!("icon.png"), &json!("banner.png"))
    );
    assert_eq!(refused.refusal(), (400, "icon_url_invalid".to_owned()));
    assert_eq!(
        alice
            .get("/api/spaces")
            .await
            .ok()
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn changed_settings_are_answered_and_shown_to_every_member() {
    let home = Home::start().await;
    let mut socket = home.bob.connect().await;

    let answer = home
        .alice
        .patch(
            &home.path(""),
            &json!({
                "name": "  Harbour  ",
                "description": format!("  {}  ", "d".repeat(300)),
                "visibility": "request",
                "ownerTitle": "Captain",
                "ownerDisplay": { "crown": true, "color": "#A0B1C2" },
                "unknown": 1,
            }),
        )
        .await
        .ok();
    let shown = socket.wait_for("space_updated").await;

    assert_eq!(answer["name"], "Harbour");
    assert_eq!(answer["description"], "d".repeat(200));
    assert_eq!(answer["visibility"], "request");
    assert_eq!(answer["ownerTitle"], "Captain");
    assert_eq!(
        answer["ownerDisplay"],
        json!({ "hoisted": true, "color": "#a0b1c2", "colorOverridesRoles": false, "crown": true, "mentionable": false })
    );
    assert_eq!(shown["space"], answer);
}

#[rstest]
#[case::nothing(json!({}), 400, "no_fields_to_update")]
#[case::no_name(json!({ "name": "  " }), 400, "space_name_length")]
#[case::a_long_name(json!({ "name": "n".repeat(101) }), 400, "space_name_length")]
#[case::a_color(json!({ "avatarColor": "pink-ish" }), 400, "avatar_color_invalid")]
#[case::a_visibility(json!({ "visibility": "secret" }), 400, "space_visibility_invalid")]
#[case::a_picture(json!({ "icon": "https://alice:secret@example.com/a.png" }), 400, "icon_url_invalid")]
#[case::a_banner(json!({ "banner": "missing.png" }), 400, "banner_url_invalid")]
#[case::a_blank_title(json!({ "ownerTitle": " " }), 400, "space_owner_title_invalid")]
#[case::a_display(json!({ "ownerDisplay": {} }), 400, "space_owner_display_invalid")]
#[case::a_timeout(json!({ "afkTimeoutSeconds": 61 }), 400, "space_afk_invalid_timeout")]
#[case::an_afk_channel(json!({ "afkChannelId": "1" }), 400, "space_afk_invalid_channel")]
#[case::a_wrong_type(json!({ "name": 5 }), 400, "validation_failed")]
#[tokio::test]
async fn a_setting_that_is_not_all_right_changes_nothing(
    #[case] change: Value,
    #[case] status: u16,
    #[case] code: &str,
) {
    let home = Home::start().await;
    let before = home.seen_by(&home.alice).await;
    let mut change = change;
    let fields = change.as_object_mut().unwrap();
    if !fields.is_empty() {
        fields.insert("description".to_owned(), json!("new"));
    }

    let answer = home.alice.patch(&home.path(""), &change).await;

    assert_eq!(answer.refusal(), (status, code.to_owned()));
    assert_eq!(home.seen_by(&home.alice).await, before);
}

#[tokio::test]
async fn settings_need_the_permission_and_the_look_of_the_owner_is_theirs() {
    let home = Home::start().await;
    let name = json!({ "name": "Ours" });
    let title = json!({ "name": "Ours", "ownerTitle": "Boss" });

    let without = home.bob.patch(&home.path(""), &name).await.refusal();
    home.allow(&home.bob, Permissions::MANAGE_SPACE).await;
    let with = home.bob.patch(&home.path(""), &name).await;
    let of_the_owner = home.bob.patch(&home.path(""), &title).await.refusal();
    let by_admin = home.root.patch(&home.path(""), &title).await.refusal();

    assert_eq!(without, (403, "missing_permission".to_owned()));
    assert_eq!(with.ok()["name"], "Ours");
    assert_eq!(of_the_owner, (403, "space_owner_only".to_owned()));
    assert_eq!(by_admin, (403, "space_owner_only".to_owned()));
}

#[tokio::test]
async fn a_replaced_picture_is_deleted() {
    let home = Home::start().await;
    upload(&home.server, &home.alice, "old.png").await;
    upload(&home.server, &home.alice, "new.png").await;
    let path = home.path("");

    home.alice
        .patch(&path, &json!({ "icon": "old.png" }))
        .await
        .ok();
    let new = home
        .alice
        .patch(&path, &json!({ "icon": "new.png" }))
        .await
        .ok();
    assert_eq!(new["icon"], "new.png");
    assert!(is_deleted(&home.server, "old.png").await);

    let cleared = home.alice.patch(&path, &json!({ "icon": null })).await.ok();
    assert_eq!(cleared["icon"], Value::Null);
    assert!(is_deleted(&home.server, "new.png").await);
}

#[tokio::test]
async fn nobody_may_speak_in_the_afk_channel() {
    let home = Home::start().await;
    let space = home.seen_by(&home.alice).await;
    let (text, voice) = (channel(&space, "text"), channel(&space, "voice"));

    let refused = home
        .alice
        .patch(&home.path(""), &json!({ "afkChannelId": text }))
        .await;
    let set = home
        .alice
        .patch(
            &home.path(""),
            &json!({ "afkChannelId": voice, "afkTimeoutSeconds": 60 }),
        )
        .await
        .ok();
    let after = home.seen_by(&home.alice).await;

    assert_eq!(
        refused.refusal(),
        (400, "space_afk_invalid_channel".to_owned())
    );
    assert_eq!(
        (&set["afkChannelId"], &set["afkTimeoutSeconds"]),
        (&json!(voice), &json!(60))
    );
    let speaks = |space: &Value| {
        let channels = space["channels"].as_array().unwrap();
        let own = channels
            .iter()
            .find(|channel| channel["id"] == *voice)
            .unwrap()["myPermissions"]
            .as_str()
            .unwrap()
            .to_owned();
        Permissions::parse_wire(&own)
            .unwrap()
            .contains(Permissions::SPEAK)
    };
    assert!(speaks(&space));
    assert!(!speaks(&after));

    let off = home
        .alice
        .patch(&home.path(""), &json!({ "afkChannelId": null }))
        .await
        .ok();
    assert_eq!(off["afkChannelId"], Value::Null);
    assert!(speaks(&home.seen_by(&home.alice).await));
}

#[tokio::test]
async fn a_space_changes_hands_without_the_look_of_its_old_owner() {
    let home = Home::start().await;
    let path = home.path("/transfer-ownership");
    home.alice
        .patch(
            &home.path(""),
            &json!({ "ownerTitle": "Boss", "ownerDisplay": { "crown": true, "hoisted": false } }),
        )
        .await
        .ok();
    let mut socket = home.carol.connect().await;

    let answer = home
        .alice
        .patch(&path, &json!({ "newOwnerId": home.bob.id }))
        .await
        .ok();

    assert_eq!(answer["ownerId"], home.bob.id);
    assert_eq!(answer["ownerTitle"], Value::Null);
    assert_eq!(answer["ownerDisplay"]["crown"], false);
    assert_eq!(answer["ownerDisplay"]["hoisted"], true);
    assert_eq!(
        kinds(&mut socket).await,
        ["space_updated", "space_access_changed"]
    );
    let by_the_old_one = home
        .alice
        .patch(&home.path(""), &json!({ "name": "x" }))
        .await;
    assert_eq!(by_the_old_one.refusal().0, 403);
    home.bob
        .patch(&home.path(""), &json!({ "name": "x" }))
        .await
        .ok();
}

#[tokio::test]
async fn only_the_owner_gives_a_space_away_and_only_to_a_member() {
    let home = Home::start().await;
    let path = home.path("/transfer-ownership");
    let to = |id: &str| json!({ "newOwnerId": id });

    for (person, body, expected) in [
        (&home.bob, to(&home.bob.id), (403, "space_owner_only")),
        (&home.root, to(&home.bob.id), (403, "space_owner_only")),
        (&home.alice, json!({}), (400, "new_owner_required")),
        (&home.alice, to(&home.alice.id), (400, "already_owner")),
        (
            &home.alice,
            to(&home.root.id),
            (400, "new_owner_not_member"),
        ),
        (&home.alice, to("nobody"), (400, "new_owner_not_member")),
    ] {
        let answer = person.patch(&path, &body).await;
        assert_eq!(answer.refusal().1, expected.1, "{body}");
    }
}

#[tokio::test]
async fn an_invite_code_stays_the_same_and_leads_in() {
    let home = Home::start().await;
    let dave = home.server.person("dave").await;
    let path = home.path("/invite");
    let mut socket = home.bob.connect().await;

    let code = home.bob.post(&path, &json!({})).await.ok()["inviteCode"].clone();
    let again = home.alice.post(&path, &json!({})).await.ok()["inviteCode"].clone();
    let preview = home
        .server
        .get(&format!(
            "/api/spaces/invite/{}/preview",
            code.as_str().unwrap()
        ))
        .await
        .ok();
    let joined = dave
        .post("/api/spaces/join", &json!({ "inviteCode": code }))
        .await
        .ok();
    let event = socket.wait_for("member_joined").await;

    assert_eq!(code, again);
    assert_eq!(preview["spaceId"], home.id);
    assert_eq!(preview["spaceName"], "Home");
    assert_eq!(preview["memberCount"], 3);
    assert!(preview["instanceName"].is_string());
    assert_eq!(joined["id"], home.id);
    assert_eq!(event["spaceId"], home.id);
    assert_eq!(event["member"]["userId"], dave.id);
    assert_eq!(
        home.seen_by(&dave).await["members"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
}

#[tokio::test]
async fn an_invite_that_leads_nowhere_is_refused() {
    let home = Home::start().await;
    let dave = home.server.person("dave").await;
    let code = home
        .alice
        .post(&home.path("/invite"), &json!({}))
        .await
        .ok()["inviteCode"]
        .clone();
    let other = space_of(&home.alice).await;
    let with = |code: &Value| json!({ "inviteCode": code });

    for (path, body, expected) in [
        (
            "/api/spaces/join".to_owned(),
            json!({}),
            (400, "invite_code_required"),
        ),
        (
            "/api/spaces/join".to_owned(),
            with(&json!("nope")),
            (404, "invite_not_found"),
        ),
        (
            format!("/api/spaces/{other}/join"),
            with(&code),
            (404, "invite_not_found"),
        ),
        (
            "/api/spaces/12/join".to_owned(),
            with(&code),
            (404, "space_not_found"),
        ),
    ] {
        let answer = dave.post(&path, &body).await;
        assert_eq!(
            answer.refusal(),
            (expected.0, expected.1.to_owned()),
            "{path}"
        );
    }
    let preview = home.server.get("/api/spaces/invite/nope/preview").await;
    assert_eq!(preview.refusal(), (404, "invite_not_found".to_owned()));
}

#[tokio::test]
async fn an_invite_code_is_only_for_members_who_may_invite() {
    let home = Home::start().await;
    let dave = home.server.person("dave").await;
    home.alice
        .patch(
            &home.path(&format!("/roles/{}", home.id)),
            &json!({ "permissions": Permissions::VIEW_CHANNEL.to_string() }),
        )
        .await
        .ok();

    let outside = dave.post(&home.path("/invite"), &json!({})).await;
    let inside = home.bob.post(&home.path("/invite"), &json!({})).await;

    assert_eq!(outside.refusal(), (403, "not_space_member".to_owned()));
    assert_eq!(inside.refusal(), (403, "missing_permission".to_owned()));
}

#[tokio::test]
async fn joining_twice_at_once_makes_one_member() {
    let home = Home::start().await;
    let dave = home.server.person("dave").await;
    let code = home
        .alice
        .post(&home.path("/invite"), &json!({}))
        .await
        .ok();
    let mut socket = home.bob.connect().await;

    let (a, b) = tokio::join!(
        dave.post("/api/spaces/join", &code),
        dave.post("/api/spaces/join", &code)
    );

    let mut statuses = [a.status, b.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409]);
    assert_eq!(kinds(&mut socket).await, ["member_joined"]);
}

#[tokio::test]
async fn a_space_joined_by_request_lets_nobody_in_by_code() {
    let home = Home::start().await;
    let dave = home.server.person("dave").await;
    let code = home
        .alice
        .post(&home.path("/invite"), &json!({}))
        .await
        .ok();
    home.alice
        .patch(&home.path(""), &json!({ "visibility": "request" }))
        .await
        .ok();

    let refused = dave.post("/api/spaces/join", &code).await;
    dave.post(&home.path("/request-join"), &json!({}))
        .await
        .ok();
    let waiting = dave.post("/api/spaces/join", &code).await;

    assert_eq!(refused.refusal(), (403, "join_request_required".to_owned()));
    assert_eq!(refused.json()["details"]["spaceId"], home.id);
    assert_eq!(waiting.refusal(), (409, "join_request_pending".to_owned()));
}

#[tokio::test]
async fn a_deleted_space_takes_everything_along_and_tells_its_members() {
    let home = Home::start().await;
    let space = home.seen_by(&home.alice).await;
    upload(&home.server, &home.alice, "icon.png").await;
    upload(&home.server, &home.bob, "attached.png").await;
    home.alice
        .patch(&home.path(""), &json!({ "icon": "icon.png" }))
        .await
        .ok();
    let channel = channel(&space, "text");
    let message = home
        .bob
        .post(
            &format!("/api/channels/{channel}/messages"),
            &json!({ "content": "hi" }),
        )
        .await
        .ok();
    home.sql(format!(
        "UPDATE attachments SET message_id = {} WHERE filename = 'attached.png'",
        message["id"].as_str().unwrap()
    ))
    .await;
    let mut socket = home.bob.connect().await;

    let by_a_member = home.bob.delete(&home.path("")).await.refusal();
    let by_an_admin = home.root.delete(&home.path("")).await.refusal();
    home.alice.delete(&home.path("")).await.ok();
    let events = told(&mut socket).await;

    assert_eq!(by_a_member, (403, "space_owner_only".to_owned()));
    assert_eq!(by_an_admin, (403, "space_owner_only".to_owned()));
    assert_eq!(
        events,
        [json!({ "type": "member_left", "spaceId": home.id, "userId": home.bob.id })]
    );
    assert_eq!(
        home.bob.get(&home.path("")).await.refusal().1,
        "space_not_found"
    );
    assert_eq!(home.bob.get("/api/spaces").await.ok(), json!([]));
    assert_eq!(home.alice.delete(&home.path("")).await.refusal().0, 404);
    assert!(is_deleted(&home.server, "icon.png").await);
    assert!(is_deleted(&home.server, "attached.png").await);
    for table in [
        "messages",
        "read_states",
        "roles",
        "channels",
        "attachments",
    ] {
        assert_eq!(
            home.count(format!("SELECT count(*) FROM {table}")).await,
            0,
            "{table}"
        );
    }
}
