//! The roles of a space.

use crate::spaces::{Home, kinds};
use rstest::rstest;
use serde_json::{Value, json};
use veyvox_domain::permissions::{Permissions, role_version};

const MANAGE: Permissions = Permissions::MANAGE_ROLES;

/// The names of the roles, most senior first.
fn names(space: &Value) -> Vec<&str> {
    let mut roles: Vec<_> = space["roles"].as_array().unwrap().iter().collect();
    roles.sort_by_key(|role| std::cmp::Reverse(role["position"].as_i64()));
    roles
        .into_iter()
        .map(|role| role["name"].as_str().unwrap())
        .collect()
}

fn positions(space: &Value) -> Vec<i64> {
    let roles = space["roles"].as_array().unwrap();
    let mut positions: Vec<_> = roles
        .iter()
        .map(|role| role["position"].as_i64().unwrap())
        .collect();
    positions.sort_unstable();
    positions
}

#[tokio::test]
async fn a_new_role_comes_at_the_bottom_and_everybody_looks_again() {
    let home = Home::start().await;
    home.role("first", Permissions::empty()).await;
    let mut socket = home.bob.connect().await;

    let answer = home
        .alice
        .post(
            &home.path("/roles"),
            &json!({ "name": " second ", "color": "#ff0000", "hoisted": true }),
        )
        .await;

    assert_eq!(answer.status, 201);
    let role = answer.json();
    assert_eq!(
        (&role["name"], &role["position"]),
        (&json!("second"), &json!(1))
    );
    assert_eq!(
        (&role["hoisted"], &role["mentionable"]),
        (&json!(true), &json!(false))
    );
    assert_eq!(
        role["permissions"],
        Permissions::DEFAULT_EVERYONE.to_string()
    );
    assert_eq!(kinds(&mut socket).await, ["space_access_changed"]);
    let space = home.seen_by(&home.alice).await;
    assert_eq!(names(&space)[..2], ["first", "second"]);
    assert_eq!(positions(&space), [0, 1, 2]);
    // What a role allows is only for whoever manages roles.
    let for_bob = home.seen_by(&home.bob).await;
    assert!(
        for_bob["roles"]
            .as_array()
            .unwrap()
            .iter()
            .all(|role| role.get("permissions").is_none())
    );
}

#[tokio::test]
async fn a_role_without_a_name_or_permissions_gets_what_its_creator_can_give() {
    let home = Home::start().await;
    let low = home.role("low", Permissions::empty()).await;
    let editor = home.allow(&home.bob, MANAGE).await;
    home.alice
        .patch(
            &home.path(&format!("/roles/{editor}")),
            &json!({ "above": low }),
        )
        .await
        .ok();
    home.alice
        .patch(
            &home.path(&format!("/roles/{}", home.id)),
            &json!({ "permissions": Permissions::VIEW_CHANNEL.to_string() }),
        )
        .await
        .ok();

    let role = home.bob.post(&home.path("/roles"), &json!({})).await.ok();

    assert_eq!(role["name"], "new role");
    assert_eq!(role["permissions"], Permissions::VIEW_CHANNEL.to_string());
}

#[rstest]
#[case::a_name_that_is_taken(json!({ "name": "MODS" }), 409, "role_name_taken")]
#[case::a_long_name(json!({ "name": "n".repeat(101) }), 400, "validation_failed")]
#[case::permissions_in_another_form(json!({ "permissions": "0x8" }), 400, "permissions_invalid")]
#[case::a_flag_that_is_none(json!({ "hoisted": "yes" }), 400, "validation_failed")]
#[tokio::test]
async fn a_role_that_is_not_all_right_is_refused(
    #[case] sent: Value,
    #[case] status: u16,
    #[case] code: &str,
) {
    let home = Home::start().await;
    let other = home.role("other", Permissions::empty()).await;
    home.role("Mods", Permissions::empty()).await;

    let created = home.alice.post(&home.path("/roles"), &sent).await;
    let changed = home
        .alice
        .patch(&home.path(&format!("/roles/{other}")), &sent)
        .await;

    assert_eq!(created.refusal(), (status, code.to_owned()));
    assert_eq!(changed.refusal(), (status, code.to_owned()));
}

#[tokio::test]
async fn nobody_gives_or_takes_with_a_role_what_they_do_not_have() {
    let home = Home::start().await;
    let kickers = home.role("kickers", Permissions::KICK_MEMBERS).await;
    let plain = home.role("plain", Permissions::empty()).await;
    let editor = home.role("editor", MANAGE).await;
    home.alice
        .patch(
            &home.path(&format!("/roles/{editor}")),
            &json!({ "position": 99 }),
        )
        .await
        .ok();
    home.assign(&home.bob, &[&editor]).await;
    let kick = Permissions::KICK_MEMBERS.to_string();
    let path = |role: &str| home.path(&format!("/roles/{role}"));

    let create = home
        .bob
        .post(&home.path("/roles"), &json!({ "permissions": kick }))
        .await;
    let grant = home
        .bob
        .patch(&path(&plain), &json!({ "permissions": kick }))
        .await;
    let take = home
        .bob
        .patch(&path(&kickers), &json!({ "permissions": "0" }))
        .await;
    let delete = home.bob.delete(&path(&kickers)).await;
    let admin = home
        .bob
        .patch(
            &path(&plain),
            &json!({ "permissions": Permissions::ADMINISTRATOR.to_string() }),
        )
        .await;

    for (answer, code) in [
        (create, "cannot_grant_unowned_permissions"),
        (grant, "cannot_grant_unowned_permissions"),
        (take, "cannot_change_unowned_permissions"),
        (delete, "cannot_change_unowned_permissions"),
        (admin, "cannot_grant_unowned_permissions"),
    ] {
        assert_eq!(answer.refusal(), (403, code.to_owned()));
    }
    // Its name and what they do have are free, and what stays does not count.
    home.bob
        .patch(
            &path(&kickers),
            &json!({ "name": "door", "permissions": (Permissions::KICK_MEMBERS | MANAGE).to_string() }),
        )
        .await
        .ok();
}

#[tokio::test]
async fn a_role_is_only_changed_by_who_ranks_above_it() {
    let home = Home::start().await;
    let own = home.allow(&home.bob, MANAGE).await;
    let low = home.role("low", Permissions::empty()).await;
    let mut path = home.path("/roles/");
    let len = path.len();
    let mut of = |role: &str| {
        path.truncate(len);
        path.push_str(role);
        path.clone()
    };
    let (own_path, low_path) = (of(&own), of(&low));
    let name = json!({ "name": "mine" });

    let without = home.carol.patch(&low_path, &name).await;
    let same = home.bob.patch(&own_path, &name).await;
    let delete_same = home.bob.delete(&own_path).await;
    let to_the_top = home.bob.patch(&low_path, &json!({ "position": 5 })).await;
    let above_own = home.bob.patch(&low_path, &json!({ "above": own })).await;

    assert_eq!(without.refusal(), (403, "missing_permission".to_owned()));
    for refused in [same, delete_same, to_the_top, above_own] {
        assert_eq!(refused.refusal(), (403, "role_hierarchy".to_owned()));
    }
    home.bob.patch(&low_path, &name).await.ok();
    home.bob.delete(&low_path).await.ok();
    // An instance admin ranks above everybody but the owner without being there.
    home.root.patch(&own_path, &name).await.ok();
}

#[tokio::test]
async fn a_moved_role_goes_next_to_the_one_that_is_named() {
    let home = Home::start().await;
    let a = home.role("a", Permissions::empty()).await;
    let b = home.role("b", Permissions::empty()).await;
    let c = home.role("c", Permissions::empty()).await;
    let path = |role: &str| home.path(&format!("/roles/{role}"));
    let order = async || {
        let space = home.seen_by(&home.alice).await;
        assert_eq!(positions(&space), [0, 1, 2, 3]);
        names(&space)[..3].join("")
    };
    assert_eq!(order().await, "abc");

    // `position` is from an old list and does not count.
    let moved = home
        .alice
        .patch(&path(&c), &json!({ "above": a, "position": 1 }))
        .await
        .ok();
    assert_eq!(moved["position"], 3);
    assert_eq!(order().await, "cab");
    home.alice
        .patch(&path(&c), &json!({ "below": b }))
        .await
        .ok();
    assert_eq!(order().await, "abc");
    home.alice
        .patch(&path(&a), &json!({ "above": home.id }))
        .await
        .ok();
    assert_eq!(order().await, "bca");

    for (sent, code) in [
        (json!({ "above": a }), "validation_failed"),
        (json!({ "above": b, "below": c }), "validation_failed"),
        (json!({ "below": home.id }), "validation_failed"),
        (json!({ "position": 0 }), "validation_failed"),
        (json!({ "above": "12" }), "role_not_in_space"),
        (json!({}), "no_fields_to_update"),
        (json!({ "name": " " }), "role_name_required"),
    ] {
        let answer = home.alice.patch(&path(&a), &sent).await;
        assert_eq!(answer.refusal().1, code, "{sent}");
    }
}

#[tokio::test]
async fn permissions_that_somebody_else_changed_are_not_overwritten() {
    let home = Home::start().await;
    let role = home.role("mods", Permissions::KICK_MEMBERS).await;
    let path = home.path(&format!("/roles/{role}"));
    let change = |to: Permissions, from: Permissions| json!({ "permissions": to.to_string(), "permissionsVersion": role_version(from) });

    let first = home
        .alice
        .patch(
            &path,
            &change(Permissions::BAN_MEMBERS, Permissions::KICK_MEMBERS),
        )
        .await;
    let late = home
        .alice
        .patch(&path, &change(MANAGE, Permissions::KICK_MEMBERS))
        .await;

    assert_eq!(
        first.ok()["permissions"],
        Permissions::BAN_MEMBERS.to_string()
    );
    assert_eq!(
        late.refusal(),
        (409, "role_permissions_conflict".to_owned())
    );
}

#[tokio::test]
async fn the_role_everybody_has_stays_what_it_is() {
    let home = Home::start().await;
    let everyone = home.path(&format!("/roles/{}", home.id));

    for (sent, code) in [
        (
            json!({ "mentionable": true }),
            "everyone_role_not_mentionable",
        ),
        (json!({ "hoisted": true }), "everyone_role_not_hoistable"),
        (json!({ "position": 1 }), "validation_failed"),
    ] {
        assert_eq!(home.alice.patch(&everyone, &sent).await.refusal().1, code);
    }
    assert_eq!(
        home.alice.delete(&everyone).await.refusal().1,
        "everyone_role_not_deletable"
    );
}

#[tokio::test]
async fn a_deleted_role_leaves_nobody_with_it_and_no_override() {
    let home = Home::start().await;
    home.role("top", Permissions::empty()).await;
    let role = home.allow(&home.bob, MANAGE).await;
    home.role("low", Permissions::empty()).await;
    let space = home.seen_by(&home.alice).await;
    home.sql(format!(
        "INSERT INTO channel_overrides (channel_id, target_type, target_id, allow, deny) VALUES ({}, 'role', {role}, '0', '2')",
        space["channels"][0]["id"].as_str().unwrap()
    ))
    .await;
    let path = home.path(&format!("/roles/{role}"));

    // Assigning it at the same time either comes first or finds it gone.
    let member = home.path(&format!("/members/{}", home.carol.id));
    let assign = json!({ "roleIds": [role] });
    let (deleted, assigned) =
        tokio::join!(home.alice.delete(&path), home.alice.patch(&member, &assign));

    deleted.ok();
    if assigned.status != 200 {
        assert_eq!(assigned.refusal(), (400, "role_not_in_space".to_owned()));
    }
    let after = home.seen_by(&home.alice).await;
    assert_eq!(positions(&after), [0, 1, 2]);
    assert!(
        after["members"]
            .as_array()
            .unwrap()
            .iter()
            .all(|member| member["roles"] == json!([]))
    );
    assert_eq!(
        home.count("SELECT count(*) FROM channel_overrides".to_owned())
            .await,
        0
    );
    assert_eq!(
        home.count("SELECT count(*) FROM member_roles".to_owned())
            .await,
        0
    );
    assert_eq!(
        home.bob
            .post(&home.path("/roles"), &json!({}))
            .await
            .refusal()
            .1,
        "missing_permission"
    );
    assert_eq!(
        home.alice.delete(&path).await.refusal().1,
        "role_not_in_space"
    );
}
