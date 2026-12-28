//! What somebody wants to be told about.

use rstest::rstest;
use serde_json::{Value, json};
use veyvox_domain::permissions::Permissions;

use crate::place::{Place, heard};

const NONE: Permissions = Permissions::empty();
const LIST: &str = "/api/users/@me/notification-settings";

fn of_space(place: &Place) -> String {
    format!("/api/spaces/{}/notification-settings", place.id)
}

fn of_channel(place: &Place) -> String {
    format!("/api/channels/{}/notification-settings", place.text)
}

#[tokio::test]
async fn a_setting_is_kept_and_told_to_other_windows() {
    let place = Place::new(NONE).await;
    let mut tab = place.bob.connect().await;

    let space = place
        .bob
        .patch(
            &of_space(&place),
            &json!({ "level": "all", "suppressEveryone": true }),
        )
        .await
        .ok();
    let channel = place
        .bob
        .patch(&of_channel(&place), &json!({ "mute": "indefinite" }))
        .await
        .ok();

    assert_eq!(
        (
            &space["level"],
            &space["muted"],
            &space["suppressEveryone"],
            &space["suppressRoles"]
        ),
        (&json!("all"), &json!(false), &json!(true), &json!(false))
    );
    assert_eq!(space["channelId"], Value::Null);
    assert_eq!(
        (
            &channel["channelId"],
            &channel["level"],
            &channel["muted"],
            &channel["mutedUntil"]
        ),
        (&json!(place.text), &Value::Null, &json!(true), &Value::Null)
    );
    assert_eq!(
        heard(&mut tab).await,
        [&space, &channel]
            .map(|setting| json!({ "type": "notification_settings_updated", "setting": setting }))
    );
    assert_eq!(
        place.bob.get(LIST).await.ok(),
        json!({ "settings": [space, channel] })
    );
    assert_eq!(place.owner.get(LIST).await.ok(), json!({ "settings": [] }));
}

#[tokio::test]
async fn what_is_not_sent_stays_and_nothing_chosen_is_no_setting() {
    let place = Place::new(NONE).await;
    let path = of_space(&place);
    let before = veyvox_services::clock::now();

    place
        .bob
        .patch(&path, &json!({ "level": "nothing" }))
        .await
        .ok();
    let muted = place.bob.patch(&path, &json!({ "mute": "1h" })).await.ok();
    let open = place.bob.patch(&path, &json!({ "mute": null })).await.ok();
    let nothing = place.bob.patch(&path, &json!({ "level": null })).await.ok();

    assert_eq!(
        (&muted["level"], &muted["muted"]),
        (&json!("nothing"), &json!(true))
    );
    let until = muted["mutedUntil"].as_i64().unwrap();
    assert!((3_600_000..3_660_000).contains(&(until - before)));
    assert_eq!(
        (&open["level"], &open["muted"]),
        (&json!("nothing"), &json!(false))
    );
    assert_eq!(nothing["level"], Value::Null);
    assert!(nothing["updatedAt"].as_i64() > open["updatedAt"].as_i64());
    assert_eq!(place.bob.get(LIST).await.ok(), json!({ "settings": [] }));
}

#[rstest]
#[case::nothing(json!({}))]
#[case::unknown(json!({ "volume": 3 }))]
#[case::another_level(json!({ "level": "some" }))]
#[case::another_time(json!({ "mute": "2h" }))]
#[case::no_answer(json!({ "level": "all", "suppressRoles": "yes" }))]
#[case::a_list(json!([]))]
#[tokio::test]
async fn a_change_that_cannot_be_is_refused(#[case] body: Value) {
    let place = Place::new(NONE).await;

    for path in [of_space(&place), of_channel(&place)] {
        assert_eq!(
            place.bob.patch(&path, &body).await.refusal(),
            (400, "validation_failed".to_owned())
        );
    }
}

#[tokio::test]
async fn which_mentions_count_is_not_for_one_channel() {
    let place = Place::new(NONE).await;

    let answer = place
        .bob
        .patch(
            &of_channel(&place),
            &json!({ "level": "all", "suppressRoles": false }),
        )
        .await;

    assert_eq!(answer.refusal(), (400, "validation_failed".to_owned()));
}

#[tokio::test]
async fn a_setting_is_only_for_what_somebody_sees() {
    let place = Place::new(NONE).await;
    let level = json!({ "level": "all" });
    place.bob.patch(&of_channel(&place), &level).await.ok();
    place.hide(&place.text).await;

    let hidden = place.bob.patch(&of_channel(&place), &level).await;
    let outside = place.admin.patch(&of_space(&place), &level).await;
    let outside_channel = place.admin.patch(&of_channel(&place), &level).await;
    let nowhere = place
        .bob
        .patch("/api/spaces/1/notification-settings", &level)
        .await;
    let no_channel = place
        .bob
        .patch("/api/channels/1/notification-settings", &level)
        .await;

    assert_eq!(hidden.refusal(), (403, "missing_permission".to_owned()));
    assert_eq!(outside.refusal(), (403, "not_space_member".to_owned()));
    assert_eq!(
        outside_channel.refusal(),
        (403, "not_space_member".to_owned())
    );
    assert_eq!(nowhere.refusal(), (404, "space_not_found".to_owned()));
    assert_eq!(no_channel.refusal(), (404, "channel_not_found".to_owned()));
    assert_eq!(place.bob.get(LIST).await.ok(), json!({ "settings": [] }));
}

#[tokio::test]
async fn mentions_that_do_not_count_are_not_counted_as_unread() {
    let place = Place::new(NONE).await;
    place.write(&place.owner, &place.text, "@everyone").await;
    let before = place.bob.connect().await.ready;

    place
        .bob
        .patch(&of_space(&place), &json!({ "suppressEveryone": true }))
        .await
        .ok();
    let after = place.bob.connect().await.ready;

    assert_eq!(before["unreadMentionCounts"][&place.text], 1);
    assert_eq!(after["unreadMentionCounts"][&place.text], 0);
}
