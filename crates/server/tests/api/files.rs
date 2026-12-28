use std::{fs, time::Duration};

use image::ImageFormat;
use serde_json::json;
use tokio::{io::AsyncWriteExt as _, net::TcpStream};
use veyvox_store::StoreError;

use crate::{
    common::{Person, TestServer},
    raw::{self, fetch, home, named, picture, send},
};

fn unfinished(server: &TestServer) -> usize {
    fs::read_dir(server.directory.path().join("uploads/.tus")).map_or(0, Iterator::count)
}

async fn offset(person: &Person, location: &str) -> Option<usize> {
    let answer = person.tus("HEAD", location, &[], &[]).await;
    answer.header("upload-offset")?.parse().ok()
}

#[tokio::test]
async fn a_file_in_parts_becomes_an_attachment_that_can_be_sent() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let photo = picture(1000, 500, ImageFormat::Jpeg);

    let location = alice.announce("Holiday.JPG", photo.len()).await;
    assert_eq!(offset(&alice, &location).await, Some(0));
    let part = alice.part(&location, 0, &photo[..1000]).await;
    assert_eq!(
        (part.status, part.header("upload-offset")),
        (204, Some("1000"))
    );
    assert!(part.header("upload-expires").unwrap().ends_with("GMT"));
    assert_eq!(offset(&alice, &location).await, Some(1000));

    let whole = alice.part(&location, 1000, &photo[1000..]).await;
    assert_eq!(whole.status, 200);
    let attachment = whole.json();
    let id = attachment["id"].as_str().unwrap();
    assert_eq!(attachment["filename"], format!("{id}.jpg"));
    assert_eq!(attachment["originalName"], "Holiday.JPG");
    assert_eq!(attachment["mimetype"], "image/jpeg");
    assert_eq!(
        (&attachment["width"], &attachment["height"]),
        (&json!(1000), &json!(500))
    );
    assert_eq!(attachment["thumbnailFilename"], format!("{id}_thumb.webp"));
    assert_eq!(unfinished(&server), 0);

    let small = fetch(&server, &format!("/api/uploads/{id}_thumb.webp")).await;
    assert_eq!(raw::size(&small.body), (800, 400));

    let (_, channel) = home(&alice).await;
    let message = alice
        .post(
            &format!("/api/channels/{channel}/messages"),
            &json!({ "content": "look", "attachments": [id] }),
        )
        .await
        .ok();
    assert_eq!(message["attachments"][0]["id"], id);
}

#[tokio::test]
async fn an_upload_that_was_cut_off_goes_on_where_it_stopped() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let location = alice.announce("notes.txt", 10).await;

    let token = format!("Bearer {}", alice.token);
    let head = raw::head(
        "PATCH",
        &location,
        &[
            ("Authorization", &token),
            ("Tus-Resumable", "1.0.0"),
            ("Upload-Offset", "0"),
            ("Content-Type", "application/offset+octet-stream"),
        ],
        10,
    );
    // A busy computer may not have read anything yet when it is asked. Then nothing has
    // arrived, and the part comes again.
    let mut arrived = Some(0);
    for _ in 0..50 {
        let mut stream = TcpStream::connect(server.address).await.unwrap();
        stream.write_all(head.as_bytes()).await.unwrap();
        stream.write_all(b"0123").await.unwrap();
        stream.flush().await.unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        // The connection is still open, as after a change of the network: asking how far
        // the upload is does not wait until the server gives it up.
        arrived = offset(&alice, &location).await;
        if arrived != Some(0) {
            break;
        }
    }
    assert_eq!(arrived, Some(4));

    assert_eq!(alice.part(&location, 4, b"456789").await.status, 200);
}

#[tokio::test]
async fn of_two_parts_at_once_only_one_is_taken() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let half = vec![7; 600_000];
    let location = alice.announce("a.bin", half.len() * 2).await;

    let (one, other) = tokio::join!(
        alice.part(&location, 0, &half),
        alice.part(&location, 0, &half)
    );

    let mut taken = [one.status, other.status];
    taken.sort_unstable();
    assert!(taken == [204, 409] || taken == [409, 409], "{taken:?}");
    let offset = offset(&alice, &location).await.unwrap();
    let rest = vec![7; half.len() * 2 - offset];
    let attachment = alice.part(&location, offset, &rest).await.json();
    let name = attachment["filename"].as_str().unwrap();
    assert_eq!(
        fetch(&server, &format!("/api/uploads/{name}")).await.body,
        [half.clone(), half].concat()
    );
}

#[tokio::test]
async fn a_part_has_to_fit() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let location = alice.announce("a.txt", 4).await;

    let early = alice.part(&location, 2, b"cd").await;
    assert_eq!(early.refusal(), (409, "upload_conflict".to_owned()));
    let long = alice.part(&location, 0, b"abcdef").await;
    assert_eq!(long.refusal(), (400, "validation_failed".to_owned()));

    assert_eq!(offset(&alice, &location).await, Some(0));
    let headers = [("Upload-Offset", "0")];
    let without_a_type = alice.tus("PATCH", &location, &headers, b"abcd").await;
    assert_eq!(without_a_type.refusal().1, "validation_failed");
}

#[tokio::test]
async fn an_upload_belongs_to_whoever_began_it() {
    let server = TestServer::start().await;
    let (alice, bob) = (server.person("alice").await, server.person("bob").await);
    let location = alice.announce("a.txt", 4).await;

    assert_eq!(bob.part(&location, 0, b"abcd").await.refusal().0, 403);
    assert_eq!(bob.tus("HEAD", &location, &[], &[]).await.status, 403);
    assert_eq!(bob.tus("DELETE", &location, &[], &[]).await.status, 403);
    let nobody = send(
        server.address,
        "PATCH",
        &location,
        &[("Tus-Resumable", "1.0.0")],
        b"abcd",
    );
    assert_eq!(nobody.await.refusal().1, "unauthorized");

    assert_eq!(offset(&alice, &location).await, Some(0));
}

#[tokio::test]
async fn an_upload_can_be_given_up() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let location = alice.announce("a.txt", 4).await;
    alice.part(&location, 0, b"ab").await;

    assert_eq!(alice.tus("DELETE", &location, &[], &[]).await.status, 204);

    assert_eq!(unfinished(&server), 0);
    let gone = alice.part(&location, 2, b"cd").await;
    assert_eq!(gone.refusal(), (404, "file_not_found".to_owned()));
    let elsewhere = alice.tus("HEAD", "/api/files/..%2Fveyvox.db", &[], &[]);
    assert_eq!(elsewhere.await.status, 404);
}

#[tokio::test]
async fn an_upload_nobody_goes_on_with_ends() {
    let server = TestServer::start_with(|config| config.settings.upload_lifetime_ms = 300).await;
    let alice = server.person("alice").await;
    let (one, other) = (
        alice.announce("a.txt", 4).await,
        alice.announce("b.txt", 4).await,
    );
    tokio::time::sleep(Duration::from_millis(400)).await;

    assert_eq!(alice.part(&one, 0, b"abcd").await.refusal().0, 404);
    assert_eq!(server.app.remove_expired_uploads().await.unwrap().len(), 1);
    assert_eq!(unfinished(&server), 0);
    assert_eq!(alice.tus("HEAD", &other, &[], &[]).await.status, 404);
}

#[tokio::test]
async fn an_announcement_needs_a_name_and_a_size_that_is_allowed() {
    let server = TestServer::start_with(|config| config.settings.max_upload_size = 100).await;
    let alice = server.person("alice").await;
    let name = named("a.txt");
    let announce = |length: &'static str, metadata: String| {
        let alice = alice.clone();
        async move {
            let headers = [("Upload-Length", length), ("Upload-Metadata", &metadata)];
            alice.tus("POST", "/api/files", &headers, &[]).await
        }
    };

    assert_eq!(announce("100", name.clone()).await.status, 201);
    let large = announce("101", name.clone()).await;
    assert_eq!(large.refusal(), (413, "file_too_large".to_owned()));
    for (length, metadata) in [
        ("4", String::new()),
        ("4", named(" ")),
        ("-1", name.clone()),
    ] {
        assert_eq!(announce(length, metadata).await.refusal().0, 400);
    }

    let decided = server.app.store.write(|write| {
        write.execute("UPDATE instance_settings SET max_upload_size_bytes = 3", [])?;
        Ok::<_, StoreError>(())
    });
    decided.await.unwrap();
    assert_eq!(announce("4", name).await.status, 413);
}

#[tokio::test]
async fn too_many_announcements_have_to_wait() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let headers = [("Upload-Length", "4"), ("Upload-Metadata", &named("a.txt"))];
    let mut taken = 0;
    let refused = loop {
        let answer = alice.tus("POST", "/api/files", &headers, &[]).await;
        if answer.status >= 400 {
            break answer;
        }
        taken += 1;
    };

    // More than 30 when this computer is slow: some are allowed again meanwhile.
    assert!(taken >= 30, "{taken}");
    assert_eq!(refused.refusal(), (429, "rate_limited".to_owned()));
    assert!(refused.header("retry-after").is_some());
}

#[tokio::test]
async fn an_empty_file_is_whole_at_once_and_a_small_one_can_come_along() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let name = named("a.txt");

    let headers = [("Upload-Length", "0"), ("Upload-Metadata", &name)];
    let empty = alice.tus("POST", "/api/files", &headers, &[]).await;
    assert_eq!((empty.status, &empty.json()["size"]), (201, &json!(0)));

    let headers = [
        ("Upload-Length", "3"),
        ("Upload-Metadata", &name),
        ("Content-Type", "application/offset+octet-stream"),
    ];
    let small = alice.tus("POST", "/api/files", &headers, b"abc").await;
    assert_eq!((small.status, &small.json()["size"]), (201, &json!(3)));
}

#[tokio::test]
async fn another_version_of_the_protocol_is_refused() {
    let server = TestServer::start().await;

    let answer = send(server.address, "POST", "/api/files", &[], &[]).await;

    assert_eq!(answer.status, 412);
    assert_eq!(answer.header("tus-version"), Some("1.0.0"));
}

#[tokio::test]
async fn a_photo_loses_where_it_was_taken() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let photo = picture(60, 40, ImageFormat::Jpeg);
    let secret = b"Exif\0\0where it was taken";
    let length = u16::try_from(secret.len() + 2).unwrap().to_be_bytes();
    let photo = [&photo[..2], &[0xff, 0xe1], &length, secret, &photo[2..]].concat();

    let location = alice.announce("a.jpg", photo.len()).await;
    let whole = alice.part(&location, 0, &photo).await;
    let attachment = whole.json();

    let name = attachment["filename"].as_str().unwrap();
    let stored = fetch(&server, &format!("/api/uploads/{name}")).await.body;
    assert!(!String::from_utf8_lossy(&stored).contains("where"));
    assert_eq!(attachment["size"], stored.len());
    // A client goes on until everything it has arrived.
    let arrived = whole.header("upload-offset").unwrap();
    assert_eq!(arrived, photo.len().to_string());
}

#[tokio::test]
async fn a_name_that_leads_elsewhere_is_only_a_name() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;

    let attachment = alice.upload("../../veyvox.db/../x.p\\ng", b"abc").await;

    let id = attachment["id"].as_str().unwrap();
    assert_eq!(attachment["filename"], id);
    assert_eq!(attachment["originalName"], "ng");
    assert!(server.directory.path().join("uploads").join(id).exists());
    for path in [
        "..%2Fveyvox.db",
        "%2e%2e/veyvox.db",
        ".tus",
        "..%5Cveyvox.db",
    ] {
        let answer = fetch(&server, &format!("/api/uploads/{path}")).await;
        assert_eq!(answer.status, 404, "{path}");
    }
}

#[tokio::test]
async fn what_a_file_really_is_never_runs() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let page = b"<script>alert(1)</script>";

    for (name, kind, is_saved) in [
        ("a.png", "image/png", false),
        ("a.html", "application/octet-stream", true),
        ("a.svg", "image/svg+xml", true),
        ("a.pdf", "application/pdf", true),
    ] {
        let attachment = alice.upload(name, page).await;
        let path = format!("/api/uploads/{}", attachment["filename"].as_str().unwrap());
        let answer = fetch(&server, &path).await;

        assert_eq!(answer.header("content-type"), Some(kind));
        assert_eq!(answer.header("x-content-type-options"), Some("nosniff"));
        assert_eq!(
            answer.header("content-security-policy"),
            Some("default-src 'none'; style-src 'unsafe-inline'; img-src 'self'")
        );
        assert_eq!(
            answer
                .header("content-disposition")
                .is_some_and(|value| value.starts_with("attachment")),
            is_saved
        );
        assert!(attachment["width"].is_null(), "{name} has no size");
    }
}

#[tokio::test]
async fn a_player_can_ask_for_a_part_of_a_file() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let attachment = alice.upload("a.mp4", b"0123456789").await;
    let path = format!("/api/uploads/{}", attachment["filename"].as_str().unwrap());
    let part = |range: &'static str| {
        let (address, path) = (server.address, path.clone());
        let headers = [("Range", range), ("Accept-Encoding", "gzip")];
        async move { send(address, "GET", &path, &headers, &[]).await }
    };

    let whole = fetch(&server, &path).await;
    assert_eq!(
        (
            whole.header("accept-ranges"),
            whole.header("content-length")
        ),
        (Some("bytes"), Some("10"))
    );
    assert!(whole.header("cache-control").unwrap().contains("immutable"));
    for (range, expected, content_range) in [
        ("bytes=2-4", "234", "bytes 2-4/10"),
        ("bytes=7-", "789", "bytes 7-9/10"),
        ("bytes=-2", "89", "bytes 8-9/10"),
    ] {
        let answer = part(range).await;
        assert_eq!((answer.status, &*answer.body), (206, expected.as_bytes()));
        assert_eq!(answer.header("content-range"), Some(content_range));
    }
    assert_eq!(part("bytes=10-").await.status, 416);
}

#[tokio::test]
async fn a_file_that_is_gone_from_the_disk_is_not_found() {
    let server = TestServer::start().await;
    let alice = server.person("alice").await;
    let attachment = alice.upload("a.txt", b"abc").await;
    let name = attachment["filename"].as_str().unwrap();
    fs::remove_file(server.directory.path().join("uploads").join(name)).unwrap();

    let answer = fetch(&server, &format!("/api/uploads/{name}")).await;

    assert_eq!(answer.refusal(), (404, "file_not_found".to_owned()));
}
