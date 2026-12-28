//! Stickers: somebody's own, packs of friends and spaces, and the store.

use base64::{Engine as _, prelude::BASE64_STANDARD};
use std::io::Cursor;

use image::{Delay, DynamicImage, Frame, ImageFormat, RgbaImage, codecs::gif::GifEncoder};
use serde_json::{Value, json};
use veyvox_store::StoreError;

use crate::{
    common::{Person, TestServer},
    raw::{fetch, home, picture, size},
};

fn png(width: u32, height: u32) -> String {
    BASE64_STANDARD.encode(picture(width, height, ImageFormat::Png))
}

fn moving(width: u32, frames: u8) -> String {
    let mut file = Vec::new();
    let frames = (0..frames).map(|shade| {
        let color = image::Rgba([shade * 40, 0, 0, 255]);
        let picture = RgbaImage::from_pixel(width, width, color);
        Frame::from_parts(picture, 0, 0, Delay::from_numer_denom_ms(100, 1))
    });
    GifEncoder::new(&mut file).encode_frames(frames).unwrap();
    BASE64_STANDARD.encode(file)
}

fn cat(width: u32) -> Value {
    json!({ "name": "A cat", "image": png(width, width) })
}

async fn upload(person: &Person, width: u32) -> Value {
    person.post("/api/stickers", &cat(width)).await.ok()
}

fn path_of(token: &Value) -> String {
    let token = token.as_str().unwrap();
    token[token.find("/api/").unwrap()..].to_owned()
}

#[track_caller]
fn refused(answer: &crate::common::Answer, status: u16, code: &str) {
    assert_eq!(answer.refusal(), (status, code.to_owned()));
}

#[tokio::test]
async fn a_picture_becomes_a_sticker_anybody_can_load() {
    let server = TestServer::start_with(|config| {
        config.settings.public_origin = "https://chat.example.com".to_owned();
    })
    .await;
    let alice = server.person("alice").await;

    let sticker = alice
        .post(
            "/api/stickers",
            &json!({ "name": " A cat ", "image": png(1000, 500) }),
        )
        .await
        .ok();

    let id = sticker["id"].as_str().unwrap();
    assert_eq!(sticker["name"], "A cat");
    assert_eq!(
        sticker["token"],
        format!("sticker:https://chat.example.com/api/stickers/assets/{id}.webp")
    );
    assert_eq!(alice.get("/api/stickers").await.ok(), json!([sticker]));

    let path = path_of(&sticker["token"]);
    let whole = fetch(&server, &path).await;
    assert_eq!((whole.status, size(&whole.body)), (200, (512, 256)));
    assert_eq!(whole.header("content-type"), Some("image/webp"));
    assert_eq!(whole.header("x-content-type-options"), Some("nosniff"));
    assert!(
        whole
            .header("content-security-policy")
            .unwrap()
            .contains("default-src 'none'")
    );
    assert!(whole.header("cache-control").unwrap().contains("immutable"));
    let small = fetch(&server, &format!("{path}?preview=1")).await;
    assert_eq!(size(&small.body), (128, 64));
}

#[tokio::test]
async fn a_moving_sticker_goes_on_moving() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;

    let sticker = alice
        .post(
            "/api/stickers",
            &json!({ "name": "A cat", "image": moving(20, 3) }),
        )
        .await
        .ok();

    let file = fetch(&server, &path_of(&sticker["token"])).await;
    let decoder = image::codecs::webp::WebPDecoder::new(Cursor::new(file.body)).unwrap();
    assert!(decoder.has_animation());
}

#[tokio::test]
async fn a_small_picture_that_is_missing_is_drawn_when_somebody_asks() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let sticker = upload(&alice, 300).await;
    let path = path_of(&sticker["token"]);
    let id = sticker["id"].as_str().unwrap();
    let directory = server.directory.path().join("uploads/stickers");
    let small = directory.join(format!("{id}_preview.webp"));
    std::fs::remove_file(&small).unwrap();

    let answer = fetch(&server, &format!("{path}?thumb")).await;

    assert_eq!(size(&answer.body), (128, 128));
    assert!(small.exists());

    std::fs::remove_file(directory.join(format!("{id}.webp"))).unwrap();
    let gone = fetch(&server, &path).await;
    assert_eq!(gone.refusal(), (404, "sticker_not_found".to_owned()));
}

#[tokio::test]
async fn only_ids_of_stickers_lead_to_a_file() {
    let server = TestServer::start().await;
    let unknown = "0".repeat(64);

    for name in [
        format!("{unknown}.webp"),
        "..%2f..%2fveyvox.db".to_owned(),
        unknown.clone(),
        "a.webp".to_owned(),
    ] {
        let answer = fetch(&server, &format!("/api/stickers/assets/{name}")).await;
        assert_eq!(
            answer.refusal(),
            (404, "sticker_not_found".to_owned()),
            "{name}"
        );
    }
}

#[tokio::test]
async fn what_cannot_be_a_sticker_is_refused() {
    let server = TestServer::start_with(|config| {
        config.settings.max_sticker_size = 1024 * 1024;
    })
    .await;
    let alice = server.person("alice").await;
    let send = |name: &str, image: String| {
        let (alice, body) = (alice.clone(), json!({ "name": name, "image": image }));
        async move { alice.post("/api/stickers", &body).await }
    };

    refused(
        &send("\u{200B}", png(9, 9)).await,
        400,
        "sticker_name_invalid",
    );
    refused(&send("a", "a=b".to_owned()).await, 400, "validation_failed");
    refused(&send("a", String::new()).await, 400, "validation_failed");
    let text = BASE64_STANDARD.encode("<svg onload=alert(1)>");
    refused(&send("a", text).await, 400, "sticker_invalid_image");
    let mut huge = Cursor::new(Vec::new());
    DynamicImage::new_luma8(9000, 9000)
        .write_to(&mut huge, ImageFormat::Png)
        .unwrap();
    let tiff = BASE64_STANDARD.encode(picture(9, 9, ImageFormat::Tiff));
    refused(&send("a", tiff).await, 400, "sticker_invalid_image");
    refused(
        &send("a", BASE64_STANDARD.encode(huge.into_inner())).await,
        400,
        "sticker_pixel_limit_exceeded",
    );
    let large = BASE64_STANDARD.encode(vec![0; 1024 * 1024 + 1]);
    refused(&send("a", large).await, 413, "file_too_large");
    refused(
        &server.post("/api/stickers", &cat(9)).await,
        401,
        "unauthorized",
    );
    assert_eq!(alice.get("/api/stickers").await.ok(), json!([]));
}

#[tokio::test]
async fn somebody_keeps_the_sticker_of_another_under_their_own_name() {
    let server = TestServer::start().await;
    let (alice, bob) = (server.person("alice").await, server.person("bob").await);
    let sticker = upload(&alice, 20).await;
    let id = sticker["id"].as_str().unwrap();
    let path = format!("/api/stickers/{id}/collect");
    let body = json!({ "token": sticker["token"], "name": "Mine" });

    let kept = bob.post(&path, &body).await.ok();
    assert_eq!((&kept["id"], &kept["name"]), (&json!(id), &json!("Mine")));
    let again = json!({ "token": sticker["token"], "name": "Other" });
    assert_eq!(bob.post(&path, &again).await.ok()["name"], "Mine");

    let foreign = format!("sticker:https://elsewhere.example/api/stickers/assets/{id}.webp");
    let foreign = json!({ "token": foreign, "name": "a" });
    refused(&bob.post(&path, &foreign).await, 400, "sticker_not_local");

    let own = format!("/api/stickers/{id}");
    let renamed = bob.patch(&own, &json!({ "name": "Tom" })).await.ok();
    assert_eq!(renamed["name"], "Tom");
    refused(
        &bob.patch(&own, &json!({ "name": "" })).await,
        400,
        "sticker_name_invalid",
    );
    bob.delete(&own).await.ok();
    refused(
        &bob.patch(&own, &json!({ "name": "Tom" })).await,
        404,
        "sticker_not_found",
    );
    assert_eq!(alice.get("/api/stickers").await.ok()[0]["name"], "A cat");
}

#[tokio::test]
async fn a_collection_and_uploads_have_limits() {
    let server = TestServer::start().await;
    let (alice, bob) = (server.person("alice").await, server.person("bob").await);
    let sticker = upload(&bob, 20).await;
    let user_id: i64 = alice.id.parse().unwrap();
    let filled = server.app.store.write(move |write| {
        write.execute(
            "WITH RECURSIVE n (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 200) \
             INSERT INTO sticker_assets SELECT printf('%064x', i), 0 FROM n",
            [],
        )?;
        write.execute(
            "INSERT INTO personal_stickers SELECT ?1, id, 'x', 0 FROM sticker_assets WHERE id < '0001'",
            [user_id],
        )?;
        Ok::<_, StoreError>(())
    });
    filled.await.unwrap();

    refused(
        &alice.post("/api/stickers", &cat(21)).await,
        409,
        "sticker_collection_full",
    );
    let path = format!("/api/stickers/{}/collect", sticker["id"].as_str().unwrap());
    let body = json!({ "token": sticker["token"], "name": "a" });
    refused(
        &alice.post(&path, &body).await,
        409,
        "sticker_collection_full",
    );

    let mut taken = 1;
    let too_many = loop {
        let answer = bob.post("/api/stickers", &cat(20)).await;
        if answer.status >= 400 {
            break answer;
        }
        taken += 1;
    };
    refused(&too_many, 429, "rate_limited");
    // More than 30 when this computer is slow: some are allowed again meanwhile.
    assert!(taken >= 30, "{taken}");
}

#[tokio::test]
async fn a_private_pack_is_for_whoever_made_it() {
    let server = TestServer::start().await;
    let (alice, bob) = (server.person("alice").await, server.person("bob").await);
    let favorite = upload(&alice, 20).await;
    let album = alice
        .post("/api/private-sticker-packs", &json!({ "name": "Cats" }))
        .await;
    assert_eq!(album.status, 201);
    let album = album.ok();
    let id = album["id"].as_str().unwrap();
    assert_eq!(
        (
            &album["scopeType"],
            &album["creatorName"],
            &album["itemLimit"],
            &album["canAdd"]
        ),
        (&json!("user"), &json!("alice"), &json!(30), &json!(true))
    );

    let items = format!("/api/sticker-library/packs/{id}/items");
    let item = alice.post(&items, &cat(30)).await.ok();
    let from = format!("/api/private-sticker-packs/{id}/items/from-favorite");
    let body = json!({ "favoriteId": favorite["id"] });
    let second = alice.post(&from, &body).await.ok();
    assert_eq!(
        (&second["name"], &second["token"]),
        (&json!("A cat"), &favorite["token"])
    );
    assert_eq!(
        (&item["sortOrder"], &second["sortOrder"]),
        (&json!(0), &json!(1))
    );

    let path = format!("/api/private-sticker-packs/{id}");
    let item_path = format!("{items}/{}", item["id"].as_str().unwrap());
    refused(&bob.post(&items, &cat(30)).await, 403, "forbidden");
    refused(&bob.post(&from, &body).await, 403, "forbidden");
    refused(
        &bob.patch(&path, &json!({ "name": "x" })).await,
        403,
        "forbidden",
    );
    refused(&bob.delete(&path).await, 403, "forbidden");
    refused(&bob.delete(&item_path).await, 403, "forbidden");
    refused(
        &bob.patch(&item_path, &json!({ "name": "x" })).await,
        403,
        "forbidden",
    );

    let renamed = alice
        .patch(&item_path, &json!({ "name": "Tom" }))
        .await
        .ok();
    assert_eq!(renamed["name"], "Tom");
    alice.delete(&item_path).await.ok();
    refused(&alice.delete(&item_path).await, 404, "sticker_not_found");
    assert_eq!(
        alice.patch(&path, &json!({ "name": "Dogs" })).await.ok()["name"],
        "Dogs"
    );

    let library = alice.get("/api/sticker-library").await.ok();
    assert_eq!(library["privatePacks"][0]["name"], "Dogs");
    assert_eq!(library["privatePacks"][0]["itemCount"], 1);
    assert_eq!(library["favorites"][0]["id"], favorite["id"]);
    assert!(library["favorites"][0]["createdAt"].is_i64());
    alice.delete(&path).await.ok();
    refused(&alice.delete(&path).await, 404, "sticker_pack_not_found");
    assert_eq!(
        alice.get("/api/sticker-library").await.ok()["privatePacks"],
        json!([])
    );
}

/// Lets everybody in the space do only this.
async fn allow(server: &TestServer, space_id: &str, permissions: i64) {
    let (app, space_id) = (server.app.clone(), space_id.parse().unwrap());
    let set = server.app.store.write(move |write| {
        write.execute(
            "UPDATE roles SET permissions = ?2 WHERE id = ?1",
            (space_id, permissions),
        )?;
        app.facts.refresh_space(write, space_id).unwrap();
        Ok::<_, StoreError>(())
    });
    set.await.unwrap();
}

const CREATE_STICKERS: i64 = 1 << 29;
const MANAGE_STICKERS: i64 = 1 << 30;

#[tokio::test]
async fn a_space_has_one_pack_that_follows_its_permissions() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let (bob, carol) = (server.person("bob").await, server.person("carol").await);
    let (space, _) = home(&alice).await;
    server.join(&bob, &space).await;
    let path = format!("/api/spaces/{space}/sticker-pack");

    allow(&server, &space, 0).await;
    refused(&bob.post(&path, &json!({})).await, 403, "forbidden");
    allow(&server, &space, CREATE_STICKERS).await;
    let made = bob.post(&path, &json!({})).await;
    assert_eq!(made.status, 201);
    let again = alice.post(&path, &json!({})).await;
    assert_eq!((again.status, &again.ok()["id"]), (200, &made.ok()["id"]));
    refused(&carol.post(&path, &json!({})).await, 403, "forbidden");

    let id = made.ok()["id"].as_str().unwrap().to_owned();
    let items = format!("/api/sticker-library/packs/{id}/items");
    let item = bob.post(&items, &cat(20)).await.ok();
    let item_path = format!("{items}/{}", item["id"].as_str().unwrap());
    refused(&carol.post(&items, &cat(20)).await, 403, "forbidden");
    refused(&bob.delete(&item_path).await, 403, "forbidden");

    allow(&server, &space, MANAGE_STICKERS).await;
    refused(&bob.post(&items, &cat(20)).await, 403, "forbidden");
    let library = bob.get("/api/sticker-library").await.ok();
    let shown = &library["spaces"][0];
    assert_eq!(
        (&shown["canCreate"], &shown["canManage"]),
        (&json!(false), &json!(true))
    );
    assert_eq!(shown["pack"]["items"][0]["id"], item["id"]);
    bob.delete(&item_path).await.ok();
    assert_eq!(
        carol.get("/api/sticker-library").await.ok()["spaces"],
        json!([])
    );
}

#[tokio::test]
async fn a_pack_holds_no_more_than_its_limit() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let favorite = upload(&alice, 20).await;
    let album = alice
        .post("/api/private-sticker-packs", &json!({ "name": "Cats" }))
        .await
        .ok();
    let path = format!(
        "/api/private-sticker-packs/{}/items/from-favorite",
        album["id"].as_str().unwrap()
    );
    let body = json!({ "favoriteId": favorite["id"] });

    for _ in 0..30 {
        alice.post(&path, &body).await.ok();
    }

    refused(
        &alice.post(&path, &body).await,
        400,
        "sticker_pack_limit_exceeded",
    );
    let items = format!(
        "/api/sticker-library/packs/{}/items",
        album["id"].as_str().unwrap()
    );
    refused(
        &alice.post(&items, &cat(20)).await,
        400,
        "sticker_pack_limit_exceeded",
    );
}

async fn draft(person: &Person, name: &str) -> String {
    let body = json!({ "name": name, "description": "All of them" });
    let pack = person.post("/api/sticker-packs", &body).await.ok();
    assert_eq!(
        (&pack["status"], &pack["currentVersion"]),
        (&json!("draft"), &json!(1))
    );
    pack["id"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn a_pack_is_in_the_store_once_an_admin_approved_it() {
    let server = TestServer::start().await;
    let (admin, bob) = (server.person("admin").await, server.person("bob").await);
    let id = draft(&bob, "Cats").await;
    let path = format!("/api/sticker-packs/{id}");
    let in_store = format!("/api/sticker-store/packs/{id}");
    let admin_path = format!("/api/admin/sticker-packs/{id}");
    let nothing = json!({});

    refused(
        &bob.post(&format!("{path}/submit"), &nothing).await,
        400,
        "validation_failed",
    );
    let item = bob.post(&format!("{path}/items"), &cat(20)).await.ok();
    refused(&server.get(&in_store).await, 404, "sticker_pack_not_found");
    refused(
        &bob.post(&format!("{in_store}/install"), &nothing).await,
        404,
        "sticker_pack_not_found",
    );
    refused(
        &admin.post(&format!("{admin_path}/approve"), &nothing).await,
        404,
        "sticker_pack_not_found",
    );

    let sent = bob.post(&format!("{path}/submit"), &nothing).await.ok();
    assert_eq!(sent, json!({ "success": true, "status": "pending_review" }));
    refused(
        &bob.post(&format!("{path}/items"), &cat(20)).await,
        400,
        "sticker_pack_invalid_state",
    );
    assert_eq!(server.get("/api/sticker-store/packs").await.ok(), json!([]));

    refused(
        &bob.get("/api/admin/sticker-packs/reviews").await,
        403,
        "forbidden",
    );
    refused(
        &bob.post(&format!("{admin_path}/approve"), &nothing).await,
        403,
        "forbidden",
    );
    let waiting = admin.get("/api/admin/sticker-packs/reviews").await.ok();
    assert_eq!(
        (
            &waiting[0]["id"],
            &waiting[0]["editingStatus"],
            &waiting[0]["editingVersion"]
        ),
        (&json!(id), &json!("pending_review"), &json!(1))
    );

    let approved = admin
        .post(&format!("{admin_path}/approve"), &nothing)
        .await
        .ok();
    assert_eq!(approved, json!({ "success": true, "status": "approved" }));
    let packs = server.get("/api/sticker-store/packs?q=ALL%20OF").await.ok();
    assert_eq!(
        (
            &packs[0]["name"],
            &packs[0]["itemCount"],
            &packs[0]["isInstalled"]
        ),
        (&json!("Cats"), &json!(1), &json!(false))
    );
    assert!(
        packs[0]["coverUrl"]
            .as_str()
            .unwrap()
            .contains(item["assetId"].as_str().unwrap())
    );
    assert_eq!(
        server.get("/api/sticker-store/packs?q=dogs").await.ok(),
        json!([])
    );

    admin
        .post(&format!("{in_store}/install"), &nothing)
        .await
        .ok();
    admin
        .post(&format!("{in_store}/install"), &nothing)
        .await
        .ok();
    let mine = admin.get("/api/sticker-store/my-packs").await.ok();
    assert_eq!(mine.as_array().unwrap().len(), 1);
    assert_eq!(mine[0]["items"][0]["token"], item["token"]);
    assert_eq!(admin.get(&in_store).await.ok()["isInstalled"], true);
    admin.delete(&format!("{in_store}/install")).await.ok();
    assert_eq!(
        admin.get("/api/sticker-store/my-packs").await.ok(),
        json!([])
    );
}

#[tokio::test]
async fn a_pack_in_the_store_changes_only_with_another_review() {
    let server = TestServer::start().await;
    let (admin, bob) = (server.person("admin").await, server.person("bob").await);
    let id = draft(&bob, "Cats").await;
    let path = format!("/api/sticker-packs/{id}");
    let in_store = format!("/api/sticker-store/packs/{id}");
    let admin_path = format!("/api/admin/sticker-packs/{id}");
    let nothing = json!({});
    bob.post(&format!("{path}/items"), &cat(20)).await.ok();
    bob.post(&format!("{path}/submit"), &nothing).await.ok();
    admin
        .post(&format!("{admin_path}/approve"), &nothing)
        .await
        .ok();

    refused(
        &bob.patch(&path, &json!({ "name": "x" })).await,
        400,
        "sticker_pack_invalid_state",
    );
    let next = bob
        .post(&format!("{path}/new-version"), &nothing)
        .await
        .ok();
    assert_eq!(
        (&next["newVersion"], &next["status"]),
        (&json!(2), &json!("draft"))
    );
    refused(
        &bob.post(&format!("{path}/new-version"), &nothing).await,
        400,
        "sticker_pack_invalid_state",
    );
    bob.patch(&path, &json!({ "name": "Many cats" })).await.ok();
    bob.post(&format!("{path}/items"), &cat(30)).await.ok();

    let editing = bob.get(&path).await.ok();
    assert_eq!(
        (
            &editing["name"],
            &editing["description"],
            &editing["itemCount"],
            &editing["editingVersion"]
        ),
        (
            &json!("Many cats"),
            &json!("All of them"),
            &json!(2),
            &json!(2)
        )
    );
    let shown = server.get(&in_store).await.ok();
    assert_eq!(
        (&shown["name"], &shown["itemCount"]),
        (&json!("Cats"), &json!(1))
    );

    bob.post(&format!("{path}/submit"), &nothing).await.ok();
    let body = json!({ "reviewNotes": " Too many " });
    let rejected = admin
        .post(&format!("{admin_path}/reject"), &body)
        .await
        .ok();
    assert_eq!(rejected["status"], "approved");
    let created = bob.get("/api/sticker-packs/created").await.ok();
    assert_eq!(
        (
            &created[0]["editingStatus"],
            &created[0]["reviewNotes"],
            &created[0]["status"]
        ),
        (&json!("rejected"), &json!("Too many"), &json!("approved"))
    );

    bob.post(&format!("{path}/submit"), &nothing).await.ok();
    admin
        .post(&format!("{admin_path}/approve"), &nothing)
        .await
        .ok();
    let shown = server.get(&in_store).await.ok();
    assert_eq!(
        (
            &shown["name"],
            &shown["itemCount"],
            &shown["currentVersion"]
        ),
        (&json!("Many cats"), &json!(2), &json!(2))
    );
    let created = bob.get("/api/sticker-packs/created").await.ok();
    assert_eq!(created[0]["editingStatus"], Value::Null);
}

#[tokio::test]
async fn a_draft_can_be_ordered_and_belongs_to_whoever_made_it() {
    let server = TestServer::start().await;
    let (admin, bob) = (server.person("admin").await, server.person("bob").await);
    let carol = server.person("carol").await;
    let id = draft(&bob, "Cats").await;
    let path = format!("/api/sticker-packs/{id}");
    let mut items = Vec::new();
    for width in [20, 30, 40] {
        let item = bob.post(&format!("{path}/items"), &cat(width)).await.ok();
        items.push(item["id"].as_str().unwrap().to_owned());
    }
    let [a, b, c] = [&items[0], &items[1], &items[2]];
    let order = format!("{path}/items/order");

    bob.put(&order, &json!({ "itemIds": [c, a, b] })).await.ok();
    let shown = bob.get(&path).await.ok();
    let ids: Vec<_> = (0..3)
        .map(|n| shown["items"][n]["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, [c, a, b]);
    for wrong in [json!([a, b]), json!([a, a, b]), json!([a, b, "x"])] {
        refused(
            &bob.put(&order, &json!({ "itemIds": wrong })).await,
            400,
            "validation_failed",
        );
    }

    let change = json!({ "name": "x" });
    refused(&carol.get(&path).await, 403, "forbidden");
    refused(&carol.patch(&path, &change).await, 403, "forbidden");
    refused(&admin.patch(&path, &change).await, 403, "forbidden");
    refused(
        &carol.put(&order, &json!({ "itemIds": [a, b, c] })).await,
        403,
        "forbidden",
    );
    refused(
        &carol.post(&format!("{path}/items"), &cat(20)).await,
        403,
        "forbidden",
    );
    refused(
        &carol.delete(&format!("{path}/items/{a}")).await,
        403,
        "forbidden",
    );
    refused(
        &carol.post(&format!("{path}/submit"), &json!({})).await,
        403,
        "forbidden",
    );
    refused(&carol.delete(&path).await, 403, "forbidden");
    let long = json!({ "name": "x", "description": "x".repeat(501) });
    refused(
        &bob.post("/api/sticker-packs", &long).await,
        400,
        "validation_failed",
    );
    let cover = json!({ "name": "x", "coverAssetId": "0".repeat(64) });
    refused(
        &bob.post("/api/sticker-packs", &cover).await,
        404,
        "sticker_not_found",
    );

    bob.delete(&format!("{path}/items/{a}")).await.ok();
    assert_eq!(admin.get(&path).await.ok()["itemCount"], 2);
    admin.delete(&path).await.ok();
    refused(&bob.get(&path).await, 404, "sticker_pack_not_found");
}

#[tokio::test]
async fn an_admin_can_take_a_pack_out_of_the_store() {
    let server = TestServer::start().await;
    let (admin, bob) = (server.person("admin").await, server.person("bob").await);
    let id = draft(&bob, "Cats").await;
    let path = format!("/api/admin/sticker-packs/{id}/status");
    admin.post(&path, &json!({ "status": "active" })).await.ok();
    assert_eq!(
        server.get("/api/sticker-store/packs").await.ok()[0]["id"],
        id
    );

    admin
        .post(&path, &json!({ "status": "blocked" }))
        .await
        .ok();

    assert_eq!(server.get("/api/sticker-store/packs").await.ok(), json!([]));
    let blocked = admin
        .get("/api/admin/sticker-packs?status=blocked&q=cat")
        .await
        .ok();
    assert_eq!(blocked[0]["id"], id);
    assert_eq!(
        admin
            .get("/api/admin/sticker-packs?status=draft")
            .await
            .ok(),
        json!([])
    );
    refused(
        &bob.post(&path, &json!({ "status": "active" })).await,
        403,
        "forbidden",
    );
    refused(&bob.get("/api/admin/sticker-packs").await, 403, "forbidden");
    for wrong in ["deleted", "draft", "x"] {
        refused(
            &admin.post(&path, &json!({ "status": wrong })).await,
            400,
            "validation_failed",
        );
    }
}

#[tokio::test]
async fn the_library_and_the_store_do_not_open_each_others_packs() {
    let server = TestServer::start().await;
    let (alice, bob) = (server.person("alice").await, server.person("bob").await);
    let in_store = draft(&bob, "Cats").await;
    let album = bob
        .post("/api/private-sticker-packs", &json!({ "name": "Mine" }))
        .await
        .ok();
    let album = album["id"].as_str().unwrap();

    refused(
        &alice
            .get(&format!("/api/sticker-store/packs/{album}"))
            .await,
        404,
        "sticker_pack_not_found",
    );
    refused(
        &bob.get(&format!("/api/sticker-packs/{album}")).await,
        404,
        "sticker_pack_not_found",
    );
    refused(
        &bob.post(
            &format!("/api/sticker-library/packs/{in_store}/items"),
            &cat(20),
        )
        .await,
        403,
        "forbidden",
    );
    refused(
        &bob.delete(&format!("/api/private-sticker-packs/{in_store}"))
            .await,
        404,
        "sticker_pack_not_found",
    );
}
