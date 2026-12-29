//! The own account, its password, and its bots.

use veyvox_client::{
    api::{Api, Failure},
    files::upload_picture,
};
use veyvox_domain::permissions::Permissions;
use veyvox_protocol::{
    ActivityKind, ChangeAccount, ChangePassword, DeleteAccount, ErrorCode, Patch, Status,
    bots::{BotActivity, ChangeBot},
};

use super::{Host, Notice, PASSWORD, World, enter, next};

/// The smallest picture there is: one pixel, as PNG.
const PICTURE: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0,
    0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 240, 31, 0,
    5, 0, 1, 255, 86, 199, 47, 13, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

async fn alice() -> (Host, Api) {
    let host = Host::start().await;
    let token = host.sign_up("alice").await;
    let api = host.api.signed_in(token);
    (host, api)
}

#[tokio::test]
async fn what_somebody_changes_arrives_on_their_other_devices() {
    let host = Host::start().await;
    let token = host.sign_up("alice").await;
    let mut other_device = host.connect(&token);
    let mut world = enter(&mut other_device).await;
    let api = host.api.signed_in(token);

    let change = ChangeAccount {
        display_name: Patch::Set("Alice A.".to_owned()),
        status: Some(Status::Dnd),
        developer_mode: Some(true),
        ..ChangeAccount::default()
    };
    let answer = api.change_account(&change).await.unwrap();
    assert_eq!(answer.shown_name(), "Alice A.");

    let is_changed = |world: &World| {
        let me = world.me();
        me.shown_name() == "Alice A."
            && me.status == Status::Dnd
            && me.own.is_some_and(|own| own.developer_mode)
    };
    while !is_changed(&world) {
        if let Notice::Event(event) = next(&mut other_device).await {
            world.apply(*event);
        }
    }
}

#[tokio::test]
async fn a_picture_of_the_account_is_sent_and_then_shown() {
    let (_host, api) = alice().await;

    let name = upload_picture(&api, "avatar.png", PICTURE.to_vec())
        .await
        .unwrap();
    let change = ChangeAccount {
        avatar: Patch::Set(name.clone()),
        ..ChangeAccount::default()
    };

    let user = api.change_account(&change).await.unwrap();
    assert_eq!(user.avatar, Some(name));
}

#[tokio::test]
async fn a_new_password_ends_the_old_session_and_begins_another() {
    let (host, api) = alice().await;
    let change = ChangePassword {
        current_password: PASSWORD.to_owned(),
        new_password: "battery staple".to_owned(),
    };

    let token = api.change_password(&change).await.unwrap();

    assert!(api.me().await.unwrap_err().ends_session());
    let me = host.api.signed_in(token).me().await.unwrap();
    assert_eq!(me.username, "alice");
}

#[tokio::test]
async fn a_wrong_password_changes_and_deletes_nothing() {
    let (_host, api) = alice().await;
    let change = ChangePassword {
        current_password: "wrong password".to_owned(),
        new_password: "battery staple".to_owned(),
    };
    let request = DeleteAccount {
        username: "alice".to_owned(),
        password: "wrong password".to_owned(),
    };

    let refused = api.change_password(&change).await.unwrap_err();
    assert_eq!(refused.code(), Some(ErrorCode::CurrentPasswordIncorrect));
    assert!(matches!(
        api.delete_account(&request).await,
        Err(Failure::Refused(_))
    ));
    assert_eq!(api.me().await.unwrap().username, "alice");
}

#[tokio::test]
async fn a_deleted_account_cannot_go_on() {
    let (host, api) = alice().await;
    let bob = host.api.signed_in(host.sign_up("bob").await);
    let request = |name: &str| DeleteAccount {
        username: name.to_owned(),
        password: PASSWORD.to_owned(),
    };

    bob.delete_account(&request("bob")).await.unwrap();

    assert!(bob.me().await.unwrap_err().ends_session());
    // Somebody has to look after the server.
    let refused = api.delete_account(&request("alice")).await.unwrap_err();
    assert_eq!(refused.code(), Some(ErrorCode::LastAdminCannotBeDemoted));
}

#[tokio::test]
async fn a_bot_is_made_changed_and_deleted() {
    let (_host, api) = alice().await;

    let made = api.create_bot("helper").await.unwrap();
    assert_ne!(made.token, "");
    let activity = BotActivity {
        kind: ActivityKind::Playing,
        name: "Chess".to_owned(),
    };
    let change = ChangeBot {
        display_name: Patch::Set("Helper".to_owned()),
        activity: Patch::Set(serde_json::to_value(&activity).unwrap()),
        requested_permissions: Patch::Set(Permissions::SEND_MESSAGES.to_string()),
        ..ChangeBot::default()
    };
    let bot = api.change_bot(made.bot.id, &change).await.unwrap();

    assert_eq!(bot.shown_name(), "Helper");
    assert_eq!(bot.activity, Some(activity));
    assert_eq!(bot.requested_permissions, Permissions::SEND_MESSAGES);
    assert_eq!(api.bots().await.unwrap(), std::slice::from_ref(&bot));

    api.delete_bot(bot.id).await.unwrap();
    assert_eq!(api.bots().await.unwrap(), []);
}

#[tokio::test]
async fn a_bot_has_tokens_that_end_one_by_one_or_all_at_once() {
    let (_host, api) = alice().await;
    let bot = api.create_bot("helper").await.unwrap().bot.id;

    let second = api.create_bot_token(bot, Some("laptop")).await.unwrap();
    let unnamed = api.create_bot_token(bot, None).await.unwrap();
    assert_eq!(second.shown.name.as_deref(), Some("laptop"));
    assert_eq!(unnamed.shown.name, None);
    assert_eq!(api.bot_tokens(bot).await.unwrap().tokens.len(), 3);

    api.delete_bot_token(bot, &second.shown.id).await.unwrap();
    let left = api.bot_tokens(bot).await.unwrap().tokens;
    assert!(left.iter().all(|token| token.id != second.shown.id));

    let newest = api.reset_bot_tokens(bot).await.unwrap();
    assert_ne!(newest, unnamed.token);
    assert_eq!(api.bot_tokens(bot).await.unwrap().tokens.len(), 1);
}
