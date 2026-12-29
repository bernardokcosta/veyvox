//! Own stickers, those of others, and packs on their way through the store.

use base64::{Engine as _, prelude::BASE64_STANDARD};
use bytes::Bytes;
use veyvox_client::{
    api::Api,
    files::{Content, Outbound, upload},
    link::http_client,
    stickers::{NotCollected, Source, collect},
};
use veyvox_domain::stickers::PackStatus;
use veyvox_protocol::{
    ErrorCode,
    stickers::{NewAlbum, NewPack, PackDraft},
};

use super::Host;

/// A picture of one point.
const POINT: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

fn picture() -> Vec<u8> {
    BASE64_STANDARD.decode(POINT).unwrap()
}

async fn somebody(host: &Host, name: &str) -> Api {
    let token = host.sign_up(name).await;
    host.api.signed_in(token)
}

#[tokio::test]
async fn an_own_sticker_can_be_made_renamed_and_dropped() {
    let host = Host::start().await;
    let api = somebody(&host, "alice").await;

    let made = api.upload_sticker("A cat", &picture()).await.unwrap();
    assert_eq!(api.stickers().await.unwrap(), std::slice::from_ref(&made));

    let renamed = api.rename_sticker(&made.id, "A dog").await.unwrap();
    assert_eq!(renamed.name, "A dog");
    assert_eq!(renamed.token, made.token);

    api.drop_sticker(&made.id).await.unwrap();
    assert_eq!(api.stickers().await.unwrap(), []);
}

#[tokio::test]
async fn what_is_no_picture_is_no_sticker() {
    let host = Host::start().await;
    let api = somebody(&host, "alice").await;

    let refused = api.upload_sticker("A cat", b"meow").await.unwrap_err();
    assert_eq!(refused.code(), Some(ErrorCode::StickerInvalidImage));
}

#[tokio::test]
async fn a_sticker_somebody_sent_can_be_kept() {
    let host = Host::start().await;
    let alice = somebody(&host, "alice").await;
    let bob = somebody(&host, "bob").await;
    let sent = alice.upload_sticker("A cat", &picture()).await.unwrap();

    let source = Source::of(&sent.token, bob.origin()).unwrap();
    let outside = http_client().unwrap();
    collect(&bob, &outside, &source, "Sticker").await.unwrap();

    let kept = bob.stickers().await.unwrap();
    assert_eq!(kept[0].id, sent.id);
    assert_eq!(kept[0].name, "Sticker");
}

#[tokio::test]
async fn a_sticker_of_another_server_is_kept_as_a_copy() {
    let there = Host::start().await;
    let here = Host::start().await;
    let sent = somebody(&there, "alice").await;
    let sent = sent.upload_sticker("A cat", &picture()).await.unwrap();
    let bob = somebody(&here, "bob").await;

    let source = Source::of(&sent.token, bob.origin()).unwrap();
    let outside = http_client().unwrap();
    collect(&bob, &outside, &source, "A cat").await.unwrap();

    let kept = bob.stickers().await.unwrap();
    assert_eq!(kept.len(), 1);
    assert_ne!(kept[0].token, sent.token);
}

#[tokio::test]
async fn a_picture_of_a_message_can_become_a_sticker() {
    let host = Host::start().await;
    let api = somebody(&host, "alice").await;
    let file = Outbound {
        name: "cat.png".to_owned(),
        size: picture().len() as u64,
        content: Content::Bytes(Bytes::from(picture())),
    };
    let there = upload(&api, &file, None, 0, |_| {}).await.unwrap();

    let path = format!("/api/uploads/{}", there.filename);
    let source = Source::of(&path, api.origin()).unwrap();
    let outside = http_client().unwrap();
    collect(&api, &outside, &source, "cat").await.unwrap();
    assert_eq!(api.stickers().await.unwrap()[0].name, "cat");

    let gone = Source::Upload("/api/uploads/none.png".to_owned());
    let refused = collect(&api, &outside, &gone, "cat").await.unwrap_err();
    assert_eq!(refused, NotCollected::Gone);
}

#[tokio::test]
async fn a_private_pack_has_own_stickers_and_new_ones() {
    let host = Host::start().await;
    let api = somebody(&host, "alice").await;
    let own = api.upload_sticker("A cat", &picture()).await.unwrap();
    let new = NewAlbum {
        name: "Cats".to_owned(),
        description: None,
    };
    let album = api.create_album(&new).await.unwrap();

    let first = api.add_own_to_album(&album.id, &own).await.unwrap();
    api.add_album_item(&album.id, "Another", &picture())
        .await
        .unwrap();
    api.rename_album_item(&album.id, &first.id, "The first")
        .await
        .unwrap();
    api.rename_album(&album.id, "All cats").await.unwrap();

    let library = api.sticker_library().await.unwrap();
    let album = &library.private_packs[0];
    assert_eq!(album.name, "All cats");
    let names: Vec<_> = album.items.iter().map(|item| item.name.as_str()).collect();
    assert_eq!(names, ["The first", "Another"]);

    api.remove_album_item(&album.id, &first.id).await.unwrap();
    api.delete_album(&album.id).await.unwrap();
    assert_eq!(api.sticker_library().await.unwrap().private_packs, []);
}

#[tokio::test]
async fn a_pack_is_in_the_store_once_an_admin_said_yes() {
    let host = Host::start().await;
    let admin = somebody(&host, "alice").await;
    let bob = somebody(&host, "bob").await;
    let new = NewPack {
        name: "Cats".to_owned(),
        description: Some("Only cats".to_owned()),
        cover_asset_id: None,
    };
    let PackDraft::New { id, .. } = bob.create_pack(&new).await.unwrap() else {
        panic!("a new pack is not another version of one");
    };
    bob.add_pack_item(&id, "A cat", &picture()).await.unwrap();
    let submitted = bob.submit_pack(&id).await.unwrap();
    assert_eq!(submitted.status, PackStatus::PendingReview);

    assert_eq!(admin.packs_to_review().await.unwrap()[0].id, id);
    admin.reject_pack(&id, Some("too dark")).await.unwrap();
    let mine = &bob.created_packs().await.unwrap()[0];
    let review = mine.review.clone().unwrap();
    assert_eq!(review.notes.as_deref(), Some("too dark"));

    bob.submit_pack(&id).await.unwrap();
    admin.approve_pack(&id).await.unwrap();
    assert_eq!(admin.browse_packs("cats").await.unwrap()[0].id, id);
    assert_eq!(admin.browse_packs("dogs").await.unwrap(), []);

    admin.install_pack(&id, true).await.unwrap();
    assert_eq!(admin.installed_packs().await.unwrap().len(), 1);
    let pack = admin.store_pack(&id).await.unwrap();
    assert_eq!(pack.is_installed, Some(true));
    assert_eq!(pack.items.unwrap()[0].name, "A cat");
    admin.install_pack(&id, false).await.unwrap();
    assert_eq!(admin.installed_packs().await.unwrap(), []);
}
