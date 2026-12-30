//! What a channel or a category changes about permissions, and who may change that.

use rstest::rstest;
use serde_json::{Value, json};
use veyvox_domain::permissions::Permissions;

use crate::place::{Place, heard, types};

const NONE: Permissions = Permissions::empty();
const VIEW: Permissions = Permissions::VIEW_CHANNEL;
const ROLES: Permissions = Permissions::MANAGE_ROLES;

fn forbidden(code: &str) -> (u16, String) {
    (403, code.to_owned())
}

fn conflict() -> (u16, String) {
    (409, "overrides_conflict".to_owned())
}

/// The paths of the overrides of a channel and of a category.
fn paths(place: &Place) -> [String; 2] {
    [
        format!("/api/channels/{}/overrides", place.text),
        format!("/api/categories/{}/overrides", place.text_category),
    ]
}

#[tokio::test]
async fn a_channel_that_becomes_private_is_gone_for_whoever_no_longer_sees_it() {
    let place = Place::new(NONE).await;
    place
        .set(&place.owner, &place.text, "role", &place.role, VIEW, NONE)
        .await
        .ok();
    let mut owner = place.owner.connect().await;
    let mut moderator = place.moderator.connect().await;
    let mut bob = place.bob.connect().await;
    let mut admin = place.admin.connect().await;

    place.hide(&place.text).await;

    for socket in [&mut owner, &mut moderator] {
        let events = heard(socket).await;
        assert_eq!(types(&events), ["channel_updated"]);
        assert_eq!(events[0]["channel"]["isPrivate"], true);
        assert!(events[0]["channel"]["myPermissions"].is_string());
    }
    assert_eq!(
        heard(&mut bob).await,
        [json!({ "type": "channel_deleted", "channelId": place.text, "spaceId": place.id })]
    );
    assert_eq!(heard(&mut admin).await, Vec::<Value>::new());
}

#[tokio::test]
async fn who_never_saw_a_channel_hears_nothing_of_its_overrides() {
    let place = Place::new(NONE).await;
    place.hide(&place.text).await;
    let mut bob = place.bob.connect().await;

    place
        .set(&place.owner, &place.text, "role", &place.role, VIEW, NONE)
        .await
        .ok();
    place
        .owner
        .patch(
            &format!("/api/channels/{}", place.text),
            &json!({ "name": "secret" }),
        )
        .await
        .ok();
    place
        .owner
        .delete(&format!("/api/channels/{}", place.text))
        .await
        .ok();

    assert_eq!(heard(&mut bob).await, Vec::<Value>::new());
}

#[tokio::test]
async fn a_channel_that_opens_is_new_to_who_could_not_see_it_with_what_is_unread() {
    let place = Place::new(NONE).await;
    place.hide(&place.text).await;
    place.write(&place.owner, &place.text, "hello").await;
    let mut bob = place.bob.connect().await;

    place
        .set(
            &place.owner,
            &place.text,
            "member",
            &place.bob.id,
            VIEW,
            NONE,
        )
        .await
        .ok();

    let created = bob.wait_for("channel_created").await;
    assert_eq!(created["channel"]["id"], json!(place.text));
    assert_eq!(created["channel"]["isPrivate"], true);
    let counts = bob.wait_for("channel_unread_count").await;
    assert_eq!(counts["counts"], json!({ (place.text.clone()): 1 }));
}

#[tokio::test]
async fn hiding_a_category_hides_its_channels_and_marks_it() {
    let place = Place::new(NONE).await;
    let mut bob = place.bob.connect().await;
    let [_, path] = paths(&place);

    place
        .owner
        .put(
            &path,
            &json!({ "targetType": "role", "targetId": place.id, "deny": VIEW }),
        )
        .await
        .ok();
    let hidden = heard(&mut bob).await;
    place
        .owner
        .delete(&format!("{path}/role/{}", place.id))
        .await
        .ok();
    let shown = heard(&mut bob).await;

    assert_eq!(types(&hidden), ["channel_deleted", "category_updated"]);
    assert_eq!(hidden[1]["category"]["isPrivate"], true);
    assert_eq!(types(&shown)[0], "channel_created");
    // How much is unread is counted meanwhile, so it comes before this or after it.
    let category = shown.iter().find(|it| it["type"] == "category_updated");
    assert_eq!(category.unwrap()["category"]["isPrivate"], false);
}

#[tokio::test]
async fn overrides_are_listed_changed_and_deleted() {
    let place = Place::new(NONE).await;

    for (path, name, id) in [
        (&paths(&place)[0], "channelId", &place.text),
        (&paths(&place)[1], "categoryId", &place.text_category),
    ] {
        let set =
            json!({ "targetType": "member", "targetId": place.bob.id, "allow": "2", "deny": "8" });
        let answer = place.owner.put(path, &set).await.ok();
        assert_eq!(answer["success"], true);
        assert_eq!(
            place.owner.get(path).await.ok(),
            json!([{
                (name): id, "targetType": "member", "targetId": place.bob.id,
                "allow": "2", "deny": "8", "version": answer["version"],
            }])
        );

        let gone = format!("{path}/member/{}", place.bob.id);
        for _ in 0..2 {
            assert_eq!(
                place.owner.delete(&gone).await.ok(),
                json!({ "success": true })
            );
        }
        assert_eq!(place.owner.get(path).await.ok(), json!([]));
    }
}

#[tokio::test]
async fn only_who_manages_roles_reads_and_changes_overrides() {
    let place = Place::new(Permissions::MANAGE_CHANNELS).await;
    let set =
        json!({ "targetType": "member", "targetId": place.bob.id, "allow": "0", "deny": "0" });

    for path in paths(&place) {
        for answer in [
            place.moderator.get(&path).await,
            place.moderator.put(&path, &set).await,
            place
                .moderator
                .delete(&format!("{path}/member/{}", place.bob.id))
                .await,
        ] {
            assert_eq!(answer.refusal(), forbidden("missing_permission"));
            assert_eq!(answer.json()["details"]["permission"], "MANAGE_ROLES");
        }
    }
    let sync = place
        .moderator
        .post(
            &format!("/api/channels/{}/overrides/sync", place.text),
            &json!({ "version": "x" }),
        )
        .await;
    assert_eq!(sync.refusal(), forbidden("missing_permission"));
}

#[rstest]
#[case::without_a_target(json!({}), "override_target_invalid")]
#[case::for_something_else(json!({ "targetType": "bot", "targetId": "1" }), "override_target_invalid")]
#[case::for_nobody(json!({ "targetType": "member" }), "override_target_required")]
#[case::empty_version(json!({ "targetType": "member", "targetId": "1", "version": "" }), "validation_failed")]
#[case::role_of_another_space(json!({ "targetType": "role", "targetId": "1" }), "role_not_in_space")]
#[case::negative(json!({ "targetType": "role", "targetId": "1", "allow": "-1" }), "override_bits_invalid")]
#[case::hexadecimal(json!({ "targetType": "role", "targetId": "1", "deny": "0x10" }), "override_bits_invalid")]
#[case::with_a_space(json!({ "targetType": "role", "targetId": "1", "deny": " 8" }), "override_bits_invalid")]
#[case::a_number(json!({ "targetType": "role", "targetId": "1", "deny": 8 }), "validation_failed")]
#[tokio::test]
async fn an_override_that_is_not_all_right_is_refused(#[case] body: Value, #[case] code: &str) {
    let place = Place::new(NONE).await;

    for path in paths(&place) {
        assert_eq!(
            place.owner.put(&path, &body).await.refusal(),
            (400, code.to_owned())
        );
    }
}

#[tokio::test]
async fn overrides_of_what_does_not_exist_are_not_found() {
    let place = Place::new(NONE).await;
    let set = json!({ "targetType": "member", "targetId": "1" });

    for (kind, code) in [
        ("channels", "channel_not_found"),
        ("categories", "category_not_found"),
    ] {
        let path = format!("/api/{kind}/1/overrides");
        for answer in [
            place.owner.get(&path).await,
            place.owner.put(&path, &set).await,
            place.owner.delete(&format!("{path}/member/1")).await,
        ] {
            assert_eq!(answer.refusal(), (404, code.to_owned()));
        }
    }
}

#[tokio::test]
async fn nobody_changes_overrides_of_who_is_as_high_as_they_are() {
    let place = Place::new(ROLES | VIEW).await;
    let high = place.add_role(9, NONE).await;
    let low = place.add_role(2, NONE).await;
    let path = format!("/api/channels/{}/overrides", place.text);

    for (kind, target, may) in [
        ("role", &high, false),
        ("role", &place.role, false),
        ("role", &low, true),
        ("role", &place.id, true),
        ("member", &place.owner.id, false),
        ("member", &place.bob.id, true),
        ("member", &place.moderator.id, true),
    ] {
        let set = place
            .set(&place.moderator, &place.text, kind, target, VIEW, NONE)
            .await;
        let deleted = place
            .moderator
            .delete(&format!("{path}/{kind}/{target}"))
            .await;
        if may {
            set.ok();
            deleted.ok();
        } else {
            assert_eq!(set.refusal(), forbidden("role_hierarchy"));
            assert_eq!(deleted.refusal(), forbidden("role_hierarchy"));
        }
    }
}

#[tokio::test]
async fn what_is_left_of_a_deleted_role_can_be_deleted() {
    let place = Place::new(ROLES).await;
    place
        .sql(format!(
            "INSERT INTO channel_overrides (channel_id, target_type, target_id, allow, deny) VALUES ({}, 'role', 77, 0, 0)",
            place.text
        ))
        .await;
    let path = format!("/api/channels/{}/overrides", place.text);

    place
        .moderator
        .delete(&format!("{path}/role/77"))
        .await
        .ok();

    assert_eq!(place.owner.get(&path).await.ok(), json!([]));
}

#[tokio::test]
async fn nobody_grants_denies_or_undoes_a_permission_they_lack() {
    let place = Place::new(ROLES).await;
    let ban = Permissions::BAN_MEMBERS;
    let kick = Permissions::KICK_MEMBERS;
    let bob = &place.bob.id;
    let grant = place
        .set(&place.moderator, &place.text, "member", bob, ban, NONE)
        .await;
    let deny = place
        .set(&place.moderator, &place.text, "member", bob, NONE, ban)
        .await;
    place
        .set(&place.owner, &place.text, "member", bob, kick, NONE)
        .await
        .ok();
    let undo = place
        .set(&place.moderator, &place.text, "member", bob, NONE, NONE)
        .await;
    let delete = place
        .moderator
        .delete(&format!(
            "/api/channels/{}/overrides/member/{bob}",
            place.text
        ))
        .await;
    // What somebody else set can stay while other bits change.
    place
        .set(
            &place.moderator,
            &place.text,
            "member",
            bob,
            kick | ROLES,
            NONE,
        )
        .await
        .ok();

    assert_eq!(
        grant.refusal(),
        forbidden("cannot_grant_unowned_permissions")
    );
    assert_eq!(deny.refusal(), forbidden("cannot_deny_unowned_permissions"));
    assert_eq!(
        undo.refusal(),
        forbidden("cannot_change_unowned_permissions")
    );
    assert_eq!(
        delete.refusal(),
        forbidden("cannot_change_unowned_permissions")
    );
}

#[tokio::test]
async fn an_editor_does_not_overwrite_what_they_did_not_see() {
    let place = Place::new(NONE).await;
    let owner = &place.owner;

    for path in paths(&place) {
        let set = |allow: &str, version: &str| {
            json!({
                "targetType": "member", "targetId": place.bob.id, "allow": allow, "version": version,
            })
        };
        let gone = format!("{path}/member/{}?version=", place.bob.id);

        let first = owner.put(&path, &set("2", "none")).await.ok();
        let first = first["version"].as_str().unwrap();
        assert_eq!(
            owner.put(&path, &set("4", "none")).await.refusal(),
            conflict()
        );
        let second = owner.put(&path, &set("4", first)).await.ok();
        let second = second["version"].as_str().unwrap();
        assert_eq!(
            owner.put(&path, &set("2", first)).await.refusal(),
            conflict()
        );
        assert_eq!(
            owner.delete(&format!("{gone}{first}")).await.refusal(),
            conflict()
        );
        assert_eq!(owner.delete(&gone).await.refusal().1, "validation_failed");
        owner.delete(&format!("{gone}{second}")).await.ok();
        owner.delete(&format!("{gone}{second}")).await.ok();
    }
}

#[tokio::test]
async fn nobody_is_newly_allowed_to_speak_in_the_channel_for_the_absent() {
    let place = Place::new(NONE).await;
    place
        .sql(format!(
            "UPDATE spaces SET afk_channel_id = {} WHERE id = {}",
            place.voice, place.id
        ))
        .await;
    let speak = Permissions::SPEAK;

    let newly = place
        .set(
            &place.owner,
            &place.voice,
            "member",
            &place.bob.id,
            speak,
            NONE,
        )
        .await;
    let elsewhere = place
        .set(
            &place.owner,
            &place.text,
            "member",
            &place.bob.id,
            speak,
            NONE,
        )
        .await;

    assert_eq!(newly.refusal(), (400, "override_bits_invalid".to_owned()));
    elsewhere.ok();
}

/// The version a channel has all its overrides under, as clients compute it.
async fn version_of(place: &Place, channel: &str) -> String {
    let refused = place
        .owner
        .post(
            &format!("/api/channels/{channel}/overrides/sync"),
            &json!({ "version": "wrong" }),
        )
        .await;
    assert_eq!(refused.refusal(), conflict());

    let rows = place
        .owner
        .get(&format!("/api/channels/{channel}/overrides"))
        .await
        .ok();
    let overrides = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            let bits = |name: &str| Permissions::parse_wire(row[name].as_str().unwrap()).unwrap();
            veyvox_domain::permissions::OverrideRow {
                target: veyvox_domain::permissions::OverrideTarget::from_stored(
                    row["targetType"].as_str().unwrap(),
                    row["targetId"].as_str().unwrap().parse().unwrap(),
                )
                .unwrap(),
                rule: veyvox_domain::permissions::OverrideRule {
                    allow: bits("allow"),
                    deny: bits("deny"),
                },
            }
        })
        .collect();
    veyvox_domain::permissions::override_set_version(&overrides)
}

#[tokio::test]
async fn a_channel_follows_its_category_again() {
    let place = Place::new(NONE).await;
    place.hide(&place.text).await;
    let mut bob = place.bob.connect().await;
    let path = format!("/api/channels/{}/overrides", place.text);

    let version = version_of(&place, &place.text).await;
    let answer = place
        .owner
        .post(&format!("{path}/sync"), &json!({ "version": version }))
        .await
        .ok();

    assert_eq!(answer["success"], true);
    assert_eq!(place.owner.get(&path).await.ok(), json!([]));
    assert_eq!(
        bob.wait_for("channel_created").await["channel"]["isPrivate"],
        false
    );
}

#[tokio::test]
async fn following_the_category_needs_a_category_and_what_was_seen() {
    let place = Place::new(NONE).await;
    let path = format!("/api/channels/{}/overrides/sync", place.text);

    let without_version = place.owner.post(&path, &json!({})).await;
    place
        .owner
        .patch(
            &format!("/api/channels/{}", place.text),
            &json!({ "categoryId": null }),
        )
        .await
        .ok();
    let without_category = place.owner.post(&path, &json!({ "version": "x" })).await;

    assert_eq!(
        without_version.refusal(),
        (400, "validation_failed".to_owned())
    );
    assert_eq!(
        without_category.refusal(),
        (400, "channel_not_in_category".to_owned())
    );
}

#[tokio::test]
async fn following_the_category_undoes_only_what_one_may_change() {
    let place = Place::new(ROLES).await;
    let ban = Permissions::BAN_MEMBERS;
    let path = format!("/api/channels/{}/overrides/sync", place.text);
    let set =
        json!({ "targetType": "member", "targetId": place.bob.id, "allow": ban, "deny": "0" });
    for path in paths(&place) {
        place.owner.put(&path, &set).await.ok();
    }

    // The category says the same, so nothing changes for bob.
    let version = version_of(&place, &place.text).await;
    place
        .moderator
        .post(&path, &json!({ "version": version }))
        .await
        .ok();

    place
        .set(
            &place.owner,
            &place.text,
            "member",
            &place.bob.id,
            NONE,
            ban,
        )
        .await
        .ok();
    let version = version_of(&place, &place.text).await;
    let lacks = place
        .moderator
        .post(&path, &json!({ "version": version }))
        .await;
    place
        .set(
            &place.owner,
            &place.text,
            "member",
            &place.owner.id,
            VIEW,
            NONE,
        )
        .await
        .ok();
    place
        .owner
        .delete(&format!(
            "/api/channels/{}/overrides/member/{}",
            place.text, place.bob.id
        ))
        .await
        .ok();
    let version = version_of(&place, &place.text).await;
    let below = place
        .moderator
        .post(&path, &json!({ "version": version }))
        .await;

    assert_eq!(
        lacks.refusal(),
        forbidden("cannot_change_unowned_permissions")
    );
    assert_eq!(below.refusal(), forbidden("role_hierarchy"));
}
