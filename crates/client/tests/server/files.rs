//! Files on their way there and back.

use std::path::Path;

use bytes::Bytes;
use tempfile::TempDir;
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::TcpListener,
};
use veyvox_client::{
    api::Api,
    files::{
        Content, NotMoved, Outbound, Step, Ticket, download, forget_download, give_up, upload,
    },
    link::http_client,
};
use veyvox_protocol::ErrorCode;

use super::{Cable, Host};

/// More than two parts.
const LARGE: usize = 11 * 1024 * 1024 + 7;

fn noise(length: usize) -> Bytes {
    let mut state = 7_u32;
    (0..length)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            state.to_be_bytes()[0]
        })
        .collect()
}

fn pasted(name: &str, bytes: Bytes) -> Outbound {
    Outbound {
        name: name.to_owned(),
        size: bytes.len() as u64,
        content: Content::Bytes(bytes),
    }
}

async fn on_disk(folder: &Path, name: &str, bytes: &[u8]) -> Outbound {
    let path = folder.join(name);
    tokio::fs::write(&path, bytes).await.unwrap();
    Outbound {
        name: name.to_owned(),
        size: bytes.len() as u64,
        content: Content::File(path.into()),
    }
}

/// The server and what of it a test needs, with somebody signed in.
async fn begin() -> (Host, Api, TempDir) {
    let host = Host::start().await;
    let token = host.sign_up("alice").await;
    let api = host.api.signed_in(token);
    (host, api, TempDir::new().unwrap())
}

async fn get(api: &Api, name: &str, folder: &Path) -> Vec<u8> {
    let to = folder.join("there and back");
    let from = api.origin().at(&format!("/api/uploads/{name}"));
    let http = http_client().unwrap();
    download(&http, from, &to.clone().into(), false, |_, _| {})
        .await
        .unwrap();
    tokio::fs::read(to).await.unwrap()
}

#[tokio::test]
async fn a_large_file_arrives_as_it_was() {
    let (_host, api, folder) = begin().await;
    let bytes = noise(LARGE);
    let file = on_disk(folder.path(), "größer.bin", &bytes).await;

    let mut heard = Vec::new();
    let say = |step| heard.push(step);
    let there = upload(&api, &file, None, 0, say).await.unwrap();

    assert_eq!(there.original_name, "größer.bin");
    assert_eq!(usize::try_from(there.size).unwrap(), LARGE);
    assert_eq!(get(&api, &there.filename, folder.path()).await, bytes);
    assert!(matches!(heard[0], Step::Known(_)));
    assert_eq!(heard.last(), Some(&Step::Moved(LARGE as u64)));
}

#[tokio::test]
async fn an_empty_file_arrives_too() {
    let (_host, api, _folder) = begin().await;

    let file = pasted("empty.txt", Bytes::new());
    let there = upload(&api, &file, None, 0, |_| {}).await.unwrap();

    assert_eq!(there.size, 0);
}

/// Sends a file until so much of it is there, and leaves.
#[expect(clippy::panic, reason = "a test that cannot go on has failed")]
async fn leave_after(api: &Api, file: &Outbound, enough: u64) -> Ticket {
    let (tell, mut told) = tokio::sync::mpsc::unbounded_channel();
    let mut ticket = None;
    let say = |step| {
        // Whoever left does not listen any more.
        let _ = tell.send(step);
    };
    tokio::select! {
        done = upload(api, file, None, 0, say) => panic!("it was too fast: {done:?}"),
        () = async {
            while let Some(step) = told.recv().await {
                match step {
                    Step::Known(new) => ticket = Some(new),
                    Step::Moved(moved) if moved >= enough => break,
                    Step::Moved(_) => {}
                }
            }
        } => {}
    }
    ticket.unwrap()
}

#[tokio::test]
async fn an_upload_goes_on_from_where_it_was_left() {
    let (_host, api, folder) = begin().await;
    let bytes = noise(LARGE);
    let file = pasted("a.bin", bytes.clone());
    let ticket = leave_after(&api, &file, 6 * 1024 * 1024).await;

    let mut first = None;
    let say = |step| {
        first.get_or_insert(step);
    };
    let there = upload(&api, &file, Some(ticket), 0, say).await.unwrap();

    let Some(Step::Moved(from)) = first else {
        panic!("it began again: {first:?}");
    };
    assert!(from >= 5 * 1024 * 1024, "only {from} bytes were there");
    assert_eq!(get(&api, &there.filename, folder.path()).await, bytes);
}

#[tokio::test]
async fn an_upload_the_server_forgot_begins_again() {
    let (_host, api, _folder) = begin().await;
    let file = pasted("a.bin", noise(LARGE));
    let ticket = leave_after(&api, &file, 1024).await;
    give_up(&api, &ticket).await.unwrap();

    let there = upload(&api, &file, Some(ticket), 0, |_| {}).await.unwrap();

    assert_eq!(usize::try_from(there.size).unwrap(), LARGE);
}

#[tokio::test]
async fn a_network_that_breaks_does_not_stop_an_upload() {
    let (host, api, folder) = begin().await;
    let token = host.sign_up("bob").await;
    let cable = Cable::to(host.address).await;
    let far = Api::new(http_client().unwrap(), cable.origin.clone()).signed_in(token);
    let bytes = noise(LARGE);
    let file = pasted("a.bin", bytes.clone());

    let mut has_broken = false;
    let say = |step| {
        if matches!(step, Step::Moved(moved) if moved > 7 * 1024 * 1024) && !has_broken {
            has_broken = true;
            cable.cut();
        }
    };
    let there = upload(&far, &file, None, 0, say).await.unwrap();

    assert!(has_broken);
    assert_eq!(get(&api, &there.filename, folder.path()).await, bytes);
}

#[tokio::test]
async fn a_file_that_changed_is_not_sent() {
    let (_host, api, folder) = begin().await;
    let file = on_disk(folder.path(), "a.txt", b"one").await;
    tokio::fs::write(folder.path().join("a.txt"), b"another")
        .await
        .unwrap();

    let refused = upload(&api, &file, None, 0, |_| {}).await.unwrap_err();

    assert!(matches!(refused, NotMoved::Here(_)), "{refused:?}");
}

#[tokio::test]
async fn whoever_is_not_signed_in_is_told_at_once() {
    let (host, ..) = begin().await;

    let file = pasted("a.txt", noise(10));
    let refused = upload(&host.api, &file, None, 0, |_| {}).await.unwrap_err();

    let NotMoved::Asked(failure) = refused else {
        panic!("{refused:?}");
    };
    assert!(failure.ends_session());
}

#[tokio::test]
async fn what_does_not_exist_leaves_no_file() {
    let (_host, api, folder) = begin().await;
    let to = folder.path().join("a.png");

    let from = api.origin().at("/api/uploads/nothing.png");
    let http = http_client().unwrap();
    let refused = download(&http, from, &to.clone().into(), false, |_, _| {})
        .await
        .unwrap_err();

    let NotMoved::Asked(failure) = refused else {
        panic!("{refused:?}");
    };
    assert_eq!(failure.code(), Some(ErrorCode::FileNotFound));
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
}

#[tokio::test]
async fn a_download_goes_on_from_where_it_was_left() {
    let (_host, api, folder) = begin().await;
    let bytes = noise(LARGE);
    let file = pasted("a.bin", bytes.clone());
    let there = upload(&api, &file, None, 0, |_| {}).await.unwrap();
    let from = api.origin().at(&format!("/api/uploads/{}", there.filename));
    let (http, to) = (http_client().unwrap(), folder.path().join("a.bin"));
    let half = &bytes[..LARGE / 2];
    std::fs::write(folder.path().join("a.bin.part"), half).unwrap();

    let mut first = None;
    let say = |moved, total| {
        first.get_or_insert((moved, total));
    };
    download(&http, from, &to.clone().into(), true, say)
        .await
        .unwrap();

    assert_eq!(first, Some((half.len() as u64, Some(LARGE as u64))));
    assert_eq!(std::fs::read(to).unwrap(), bytes);
    assert!(!folder.path().join("a.bin.part").exists());
}

#[tokio::test]
async fn a_download_from_whoever_cannot_go_on_begins_again() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut question = [0; 1024];
        let _ = stream.read(&mut question).await.unwrap();
        let answer = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nwhole";
        stream.write_all(answer).await.unwrap();
    });
    let folder = TempDir::new().unwrap();
    let to = folder.path().join("a.txt");
    std::fs::write(folder.path().join("a.txt.part"), b"something longer").unwrap();

    let from = format!("http://{address}/a.txt").parse().unwrap();
    download(
        &http_client().unwrap(),
        from,
        &to.clone().into(),
        true,
        |_, _| {},
    )
    .await
    .unwrap();

    assert_eq!(std::fs::read(to).unwrap(), b"whole");
}

#[tokio::test]
async fn a_download_that_is_given_up_leaves_nothing() {
    let folder = TempDir::new().unwrap();
    let to = folder.path().join("a.txt");
    std::fs::write(folder.path().join("a.txt.part"), b"half").unwrap();

    forget_download(&to.clone().into()).await;

    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
}
