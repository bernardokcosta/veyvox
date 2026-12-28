//! Who is in a space: their roles and names, leaving, and being sent away.

use crate::{
    common::Person,
    spaces::{Home, kinds, told},
};
use rstest::rstest;
use serde_json::{Value, json};
use veyvox_domain::{
    ids::{RoleId, UserId},
    permissions::Permissions,
};
use veyvox_services::Failure;

/// Turns somebody into a bot of the space with a managed role, as adding one does.
async fn managed_role(home: &Home, bot: &Person, permissions: Permissions) -> String {
    home.sql(format!(
        "UPDATE users SET is_bot = 1, display_name = 'Helper' WHERE id = {}",
        bot.id
    ))
    .await;
    let app = home.server.app.clone();
    let (space_id, bot_id): (_, UserId) = (home.id.parse().unwrap(), bot.id.parse().unwrap());
    let role: Result<RoleId, Failure> = home
        .server
        .app
        .store
        .write(move |write| {
            app.facts.refresh_account(write, bot_id)?;
            app.create_managed_role(write, space_id, bot_id, permissions)
        })
        .await;
    role.unwrap().to_string()
}

fn member<'a>(space: &'a Value, person: &Person) -> Option<&'a Value> {
    let members = space["members"].as_array().unwrap();
    members.iter().find(|member| member["userId"] == person.id)
}

#[tokio::test]
async fn members_are_listed_for_members() {
    let home = Home::start().await;
    let list = home.bob.get(&home.path("/members")).await.ok();

    assert_eq!(list.as_array().unwrap().len(), 3);
    assert_eq!(
        home.root.get(&home.path("/members")).await.refusal(),
        (403, "not_space_member".to_owned())
    );
}

#[tokio::test]
async fn somebody_who_leaves_is_told_last_and_hears_nothing_more() {
    let home = Home::start().await;
    let mut bob = home.bob.connect().await;
    let mut carol = home.carol.connect().await;

    home.bob
        .delete(&home.path(&format!("/members/{}", home.bob.id)))
        .await
        .ok();
    home.role("later", Permissions::empty()).await;

    assert_eq!(kinds(&mut bob).await, ["member_left"]);
    assert_eq!(
        kinds(&mut carol).await,
        ["member_left", "space_access_changed"]
    );
    assert_eq!(
        home.bob.get(&home.path("")).await.refusal(),
        (403, "not_space_member".to_owned())
    );
}

#[tokio::test]
async fn kicking_needs_the_permission_and_a_higher_rank() {
    let home = Home::start().await;
    let dave = home.server.person("dave").await;
    home.server.join(&dave, &home.id).await;
    let kick = Permissions::KICK_MEMBERS;
    let path = |person: &Person| home.path(&format!("/members/{}", person.id));

    let without = home.bob.delete(&path(&dave)).await;
    let role = home.allow(&home.bob, kick).await;
    home.assign(&home.carol, &[&role]).await;
    let equal = home.bob.delete(&path(&home.carol)).await;
    let owner = home.bob.delete(&path(&home.alice)).await;
    let outside = home.bob.delete(&path(&home.root)).await;
    let themself = home.alice.delete(&path(&home.alice)).await;

    assert_eq!(without.refusal(), (403, "missing_permission".to_owned()));
    assert_eq!(equal.refusal(), (403, "role_hierarchy".to_owned()));
    assert_eq!(owner.refusal(), (400, "cannot_target_owner".to_owned()));
    assert_eq!(outside.refusal(), (404, "member_not_found".to_owned()));
    assert_eq!(themself.refusal().1, "space_owner_cannot_leave");
    home.bob.delete(&path(&dave)).await.ok();
    home.root.delete(&path(&home.carol)).await.ok();
}

#[tokio::test]
async fn somebody_who_comes_back_has_their_roles_again() {
    let home = Home::start().await;
    let role = home.allow(&home.bob, Permissions::KICK_MEMBERS).await;
    let code = home
        .alice
        .post(&home.path("/invite"), &json!({}))
        .await
        .ok();
    home.bob
        .delete(&home.path(&format!("/members/{}", home.bob.id)))
        .await
        .ok();
    let mut carol = home.carol.connect().await;

    home.bob.post("/api/spaces/join", &code).await.ok();

    let event = carol.wait_for("member_joined").await;
    assert_eq!(event["member"]["roles"][0]["id"], role);
    assert!(event["member"]["roles"][0].get("permissions").is_none());
    home.bob
        .delete(&home.path(&format!("/members/{}", home.carol.id)))
        .await
        .ok();
}

#[tokio::test]
async fn roles_and_nickname_change_together_and_everybody_sees_it() {
    let home = Home::start().await;
    let role = home.role("mods", Permissions::KICK_MEMBERS).await;
    let mut carol = home.carol.connect().await;
    let path = home.path(&format!("/members/{}", home.bob.id));

    let answer = home
        .alice
        .patch(&path, &json!({ "roleIds": [role], "nickname": " Bobby " }))
        .await
        .ok();
    let events = told(&mut carol).await;

    assert_eq!(answer["nickname"], "Bobby");
    assert_eq!(answer["roles"][0]["id"], role);
    assert_eq!(events[0]["type"], "space_access_changed");
    assert_eq!(events[1]["type"], "member_updated");
    assert_eq!(events[1]["member"], answer);
    assert!(answer["roles"][0].get("permissions").is_none());

    // Everybody chooses their own nickname, and only that is announced.
    let own = home
        .bob
        .patch(&path, &json!({ "nickname": null }))
        .await
        .ok();
    assert_eq!(own["nickname"], Value::Null);
    assert_eq!(kinds(&mut carol).await, ["member_updated"]);
}

#[tokio::test]
async fn a_nickname_of_somebody_else_needs_the_permission_and_a_higher_rank() {
    let home = Home::start().await;
    let name = json!({ "nickname": "x" });
    let path = |person: &Person| home.path(&format!("/members/{}", person.id));

    let without = home.bob.patch(&path(&home.carol), &name).await;
    let role = home.allow(&home.bob, Permissions::MANAGE_SPACE).await;
    home.bob.patch(&path(&home.carol), &name).await.ok();
    let owner = home.bob.patch(&path(&home.alice), &name).await;
    home.assign(&home.carol, &[&role]).await;
    let equal = home.bob.patch(&path(&home.carol), &name).await;
    let long = home
        .bob
        .patch(&path(&home.bob), &json!({ "nickname": "n".repeat(33) }))
        .await;
    let outside = home.alice.patch(&path(&home.root), &name).await;

    assert_eq!(without.refusal(), (403, "missing_permission".to_owned()));
    assert_eq!(owner.refusal(), (403, "space_owner_only".to_owned()));
    assert_eq!(equal.refusal(), (403, "role_hierarchy".to_owned()));
    assert_eq!(long.refusal(), (400, "member_nickname_invalid".to_owned()));
    assert_eq!(outside.refusal(), (404, "member_not_found".to_owned()));
}

#[rstest]
#[case::nothing(|_: &str, _: &str| json!({}), "validation_failed")]
#[case::twice(|role: &str, _: &str| json!({ "roleIds": [role, role] }), "role_ids_invalid")]
#[case::unknown(|_: &str, _: &str| json!({ "roleIds": ["12"] }), "role_not_in_space")]
#[case::everybody(|_: &str, space: &str| json!({ "roleIds": [space] }), "everyone_role_not_assignable")]
#[case::no_list(|_: &str, _: &str| json!({ "roleIds": "12" }), "validation_failed")]
#[case::half_right(|role: &str, _: &str| json!({ "roleIds": [role], "nickname": "\u{202e}x" }), "member_nickname_invalid")]
#[tokio::test]
async fn a_change_of_a_member_that_is_not_all_right_changes_nothing(
    #[case] change: fn(&str, &str) -> Value,
    #[case] code: &str,
) {
    let home = Home::start().await;
    let role = home.role("mods", Permissions::empty()).await;
    let path = home.path(&format!("/members/{}", home.bob.id));

    let answer = home.alice.patch(&path, &change(&role, &home.id)).await;

    assert_eq!(answer.refusal(), (400, code.to_owned()));
    let space = home.seen_by(&home.alice).await;
    assert_eq!(member(&space, &home.bob).unwrap()["roles"], json!([]));
}

#[tokio::test]
async fn roles_are_given_only_from_above_and_with_what_one_has() {
    let home = Home::start().await;
    let top = home.role("top", Permissions::empty()).await;
    let editor = home.allow(&home.bob, Permissions::MANAGE_ROLES).await;
    let kickers = home.role("kickers", Permissions::KICK_MEMBERS).await;
    let plain = home.role("plain", Permissions::empty()).await;
    let path = |person: &Person| home.path(&format!("/members/{}", person.id));
    let give = |role: &str| json!({ "roleIds": [role] });

    let without = home.carol.patch(&path(&home.bob), &give(&plain)).await;
    let own = home.bob.patch(&path(&home.bob), &give(&plain)).await;
    let higher = home.bob.patch(&path(&home.carol), &give(&top)).await;
    let same = home.bob.patch(&path(&home.carol), &give(&editor)).await;
    let unheld = home.bob.patch(&path(&home.carol), &give(&kickers)).await;
    home.assign(&home.carol, &[&top]).await;
    let of_a_higher_one = home.bob.patch(&path(&home.carol), &give(&plain)).await;

    assert_eq!(without.refusal().1, "missing_permission");
    assert_eq!(own.refusal(), (400, "cannot_change_own_roles".to_owned()));
    for refused in [higher, same, of_a_higher_one] {
        assert_eq!(refused.refusal(), (403, "role_hierarchy".to_owned()));
    }
    assert_eq!(unheld.refusal().1, "cannot_grant_unowned_permissions");

    // What stays is not given again, and taking needs only the rank.
    home.assign(&home.carol, &[&kickers]).await;
    home.bob
        .patch(&path(&home.carol), &json!({ "roleIds": [kickers, plain] }))
        .await
        .ok();
    home.bob
        .patch(&path(&home.carol), &json!({ "roleIds": [] }))
        .await
        .ok();
}

#[tokio::test]
async fn one_role_is_given_and_taken_under_the_same_rules() {
    let home = Home::start().await;
    home.allow(&home.bob, Permissions::MANAGE_ROLES).await;
    let kickers = home.role("kickers", Permissions::KICK_MEMBERS).await;
    let plain = home.role("plain", Permissions::empty()).await;
    let roles = home.path(&format!("/members/{}/roles", home.carol.id));
    let body = |role: &str| json!({ "roleId": role });
    let mut socket = home.carol.connect().await;

    let unheld = home.bob.post(&roles, &body(&kickers)).await;
    let own = home
        .bob
        .post(
            &home.path(&format!("/members/{}/roles", home.bob.id)),
            &body(&plain),
        )
        .await;
    let outside = home
        .alice
        .post(
            &home.path(&format!("/members/{}/roles", home.root.id)),
            &body(&plain),
        )
        .await;
    let everyone = home.alice.post(&roles, &body(&home.id)).await;
    let unknown = home.alice.delete(&format!("{roles}/12")).await;

    assert_eq!(unheld.refusal().1, "cannot_grant_unowned_permissions");
    assert_eq!(own.refusal().1, "cannot_change_own_roles");
    assert_eq!(outside.refusal().1, "member_not_found");
    assert_eq!(everyone.refusal().1, "everyone_role_not_assignable");
    assert_eq!(unknown.refusal().1, "role_not_in_space");
    assert_eq!(kinds(&mut socket).await, [""; 0]);

    home.bob.post(&roles, &body(&plain)).await.ok();
    let space = home.seen_by(&home.bob).await;
    assert_eq!(
        member(&space, &home.carol).unwrap()["roles"][0]["id"],
        plain
    );
    home.bob.delete(&format!("{roles}/{plain}")).await.ok();
    let space = home.seen_by(&home.bob).await;
    assert_eq!(member(&space, &home.carol).unwrap()["roles"], json!([]));
    assert_eq!(
        kinds(&mut socket).await,
        ["space_access_changed", "space_access_changed"]
    );
}

#[tokio::test]
async fn the_role_of_a_bot_is_only_for_that_bot_and_goes_with_it() {
    let home = Home::start().await;
    home.role("Helper", Permissions::empty()).await;
    let role = managed_role(&home, &home.bob, Permissions::KICK_MEMBERS).await;
    let bot = home.path(&format!("/members/{}", home.bob.id));
    let other = home.path(&format!("/members/{}", home.carol.id));

    let space = home.seen_by(&home.alice).await;
    let roles = space["roles"].as_array().unwrap();
    let shown = roles.iter().find(|shown| shown["id"] == role).unwrap();
    assert_eq!(shown["name"], "Helper (2)");
    assert_eq!(shown["managedBotId"], home.bob.id);
    assert_eq!(shown["position"], 1);

    let given = home
        .alice
        .patch(&other, &json!({ "roleIds": [role] }))
        .await;
    let taken = home.alice.delete(&format!("{bot}/roles/{role}")).await;
    let deleted = home
        .alice
        .delete(&home.path(&format!("/roles/{role}")))
        .await;
    for refused in [given, taken, deleted] {
        assert_eq!(refused.refusal(), (400, "role_managed_by_bot".to_owned()));
    }
    let emptied = home.alice.patch(&bot, &json!({ "roleIds": [] })).await.ok();
    assert_eq!(emptied["roles"][0]["id"], role);

    let mut carol = home.carol.connect().await;
    home.alice.delete(&bot).await.ok();
    assert_eq!(
        kinds(&mut carol).await,
        ["member_left", "space_access_changed"]
    );
    let after = home.seen_by(&home.alice).await;
    assert_eq!(after["roles"].as_array().unwrap().len(), 2);
    assert!(member(&after, &home.bob).is_none());
    assert_eq!(
        home.count("SELECT count(*) FROM member_roles".to_owned())
            .await,
        0
    );
}

#[tokio::test]
async fn a_ban_takes_somebody_out_for_good_and_says_why() {
    let home = Home::start().await;
    home.allow(&home.bob, Permissions::KICK_MEMBERS).await;
    let code = home
        .alice
        .post(&home.path("/invite"), &json!({}))
        .await
        .ok();
    let mut bob = home.bob.connect().await;
    let bans = home.path("/bans");

    home.alice
        .post(&bans, &json!({ "userId": home.bob.id, "reason": " spam " }))
        .await
        .ok();

    let events = told(&mut bob).await;
    assert_eq!(events[0]["type"], "member_left");
    assert_eq!(
        events[1],
        json!({ "type": "member_banned", "spaceId": home.id, "reason": "spam" })
    );
    assert_eq!(events.len(), 2);
    assert_eq!(
        home.bob.post("/api/spaces/join", &code).await.refusal(),
        (403, "user_banned".to_owned())
    );
    let list = home.alice.get(&bans).await.ok();
    assert_eq!(list[0]["userId"], home.bob.id);
    assert_eq!(list[0]["user"]["username"], "bob");
    assert_eq!(list[0]["moderator"]["username"], "alice");
    assert_eq!(list[0]["bannedBy"], home.alice.id);

    let again = home
        .alice
        .post(&bans, &json!({ "userId": home.bob.id }))
        .await;
    assert_eq!(again.refusal(), (409, "already_banned".to_owned()));
    let unban = format!("{bans}/{}", home.bob.id);
    home.alice.delete(&unban).await.ok();
    assert_eq!(
        home.alice.delete(&unban).await.refusal(),
        (404, "ban_not_found".to_owned())
    );
    home.bob.post("/api/spaces/join", &code).await.ok();
    let space = home.seen_by(&home.alice).await;
    assert_eq!(member(&space, &home.bob).unwrap()["roles"], json!([]));
}

#[tokio::test]
async fn banning_needs_the_permission_and_a_higher_rank() {
    let home = Home::start().await;
    let dave = home.server.person("dave").await;
    let bans = home.path("/bans");
    let of = |person: &Person| json!({ "userId": person.id });

    let without = home.bob.post(&bans, &of(&home.carol)).await;
    let list = home.bob.get(&bans).await;
    let unban = home.bob.delete(&format!("{bans}/{}", dave.id)).await;
    for refused in [without, list, unban] {
        assert_eq!(refused.refusal(), (403, "missing_permission".to_owned()));
    }

    let role = home.allow(&home.bob, Permissions::BAN_MEMBERS).await;
    home.assign(&home.carol, &[&role]).await;
    for (body, code) in [
        (json!({}), "user_id_required"),
        (of(&home.alice), "cannot_target_owner"),
        (of(&home.bob), "cannot_target_self"),
        (of(&home.carol), "role_hierarchy"),
        (json!({ "userId": "12" }), "user_not_found"),
    ] {
        assert_eq!(home.bob.post(&bans, &body).await.refusal().1, code);
    }

    // Leaving does not make somebody easier to ban.
    home.carol
        .delete(&home.path(&format!("/members/{}", home.carol.id)))
        .await
        .ok();
    assert_eq!(
        home.bob.post(&bans, &of(&home.carol)).await.refusal().1,
        "role_hierarchy"
    );
    home.bob.post(&bans, &of(&dave)).await.ok();
}

#[tokio::test]
async fn a_bot_leaves_no_override_behind_and_its_role_follows_its_name() {
    let home = Home::start().await;
    let role = managed_role(&home, &home.bob, Permissions::empty()).await;
    let channel = home.seen_by(&home.alice).await["channels"][0]["id"].clone();
    let channel = channel.as_str().unwrap();
    home.sql(format!(
        "INSERT INTO channel_overrides (channel_id, target_type, target_id, allow, deny) \
         VALUES ({channel}, 'member', {}, '0', '2'), ({channel}, 'role', {role}, '0', '2'), \
                ({channel}, 'member', {}, '0', '2')",
        home.bob.id, home.carol.id
    ))
    .await;
    let mut carol = home.carol.connect().await;

    let (app, bot_id): (_, UserId) = (home.server.app.clone(), home.bob.id.parse().unwrap());
    let renamed = home.server.app.store.write(move |write| {
        write.execute(
            "UPDATE users SET display_name = 'Butler' WHERE id = ?1",
            [bot_id],
        )?;
        app.rename_managed_roles(write, bot_id)?;
        app.rename_managed_roles(write, bot_id)
    });
    renamed.await.unwrap();

    let space = home.seen_by(&home.alice).await;
    let roles = space["roles"].as_array().unwrap();
    let shown = roles.iter().find(|shown| shown["id"] == role).unwrap();
    assert_eq!(shown["name"], "Butler");
    assert_eq!(kinds(&mut carol).await, ["space_access_changed"]);

    let bot = home.path(&format!("/members/{}", home.bob.id));
    home.bob.delete(&bot).await.ok();
    assert_eq!(
        home.count(format!(
            "SELECT count(*) FROM channel_overrides WHERE target_id <> {}",
            home.carol.id
        ))
        .await,
        0
    );
    assert_eq!(
        home.count("SELECT count(*) FROM channel_overrides".to_owned())
            .await,
        1
    );
}

#[tokio::test]
async fn an_instance_admin_manages_members_without_being_one() {
    let home = Home::start().await;
    let role = home.role("mods", Permissions::KICK_MEMBERS).await;
    let path = home.path(&format!("/members/{}", home.bob.id));

    let answer = home
        .root
        .patch(&path, &json!({ "roleIds": [role], "nickname": "Bobby" }))
        .await
        .ok();
    let owner = home
        .root
        .delete(&home.path(&format!("/members/{}", home.alice.id)))
        .await;

    assert_eq!(answer["roles"][0]["id"], role);
    assert_eq!(answer["nickname"], "Bobby");
    assert_eq!(owner.refusal().1, "cannot_target_owner");
}
