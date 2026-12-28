//! A game that does what it is told, and a server where it is published.

use std::{
    collections::HashMap,
    fmt::Write as _,
    io::Write as _,
    net::SocketAddr,
    sync::{Arc, Mutex},
};

use axum::{
    Router,
    extract::State,
    http::{HeaderMap, StatusCode, Uri, header},
    response::{IntoResponse as _, Response},
};
use flate2::{Compression, write::GzEncoder};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use tokio::net::TcpListener;

/// The server part of the game. It has one room at a time, `r1`. Whoever looks into it
/// sees what the server asked the game for that. A command is one of these:
///
/// - `{"act":"~h","call":{…}}` asks the server for this, and answers what it says.
/// - `{"act":"~a","call":{…}}` answers this.
/// - `{"act":"~e"}` closes the room.
/// - `{"act":"~c"}` crashes, also as what a new room is opened with.
#[expect(clippy::too_many_lines, reason = "nearly all of it is the module")]
pub fn module() -> Vec<u8> {
    const RETURN: &str = r#"{"type":"return","value":"#;
    const OFFSETS: [i32; 5] = [100, 200, 400, 500, 600];
    let texts = [
        framed(&format!("{RETURN}null}}")),
        framed(&format!(
            r#"{RETURN}{{"roomId":"r1","result":{{"hello":"you"}}}}}}"#
        )),
        framed(&format!(
            r#"{RETURN}[{{"roomId":"r1","phase":"lobby","playerCount":1}}]}}"#
        )),
        framed(&format!("{RETURN}[]}}")),
        RETURN.as_bytes().to_vec(),
    ];
    let mut data = String::new();
    for (at, text) in OFFSETS.iter().zip(&texts) {
        let _ = write!(data, "(data (i32.const {at}) \"");
        for byte in text {
            let _ = write!(data, "\\{byte:02x}");
        }
        data.push_str("\")\n");
    }
    let [null, created, listed, nothing, start] = OFFSETS;
    let method = r#"{"type":"call","method":""#.len();
    let start_length = RETURN.len();
    let call = r#"h","call":"#.len();

    let text = format!(
        r#"(module
          (import "wasi_snapshot_preview1" "fd_read"
            (func $fd_read (param i32 i32 i32 i32) (result i32)))
          (import "wasi_snapshot_preview1" "fd_write"
            (func $fd_write (param i32 i32 i32 i32) (result i32)))
          (memory (export "memory") 4)
          (global $in i32 (i32.const 65536))
          (global $answer i32 (i32.const 131072))
          (global $open (mut i32) (i32.const 0))
          {data}
          (func $get (param $at i32) (param $size i32) (result i32)
            (i32.store (i32.const 0) (local.get $at))
            (i32.store (i32.const 4) (local.get $size))
            (drop (call $fd_read (i32.const 0) (i32.const 0) (i32.const 1) (i32.const 8)))
            (i32.load (i32.const 8)))
          ;; Puts a message with its length at a place, and returns its length.
          (func $read (param $at i32) (result i32)
            (if (i32.eqz (call $get (local.get $at) (i32.const 4))) (then (return (i32.const 0))))
            (call $get (i32.add (local.get $at) (i32.const 4)) (i32.load (local.get $at))))
          (func $write (param $at i32) (param $size i32)
            (i32.store (i32.const 0) (local.get $at))
            (i32.store (i32.const 4) (local.get $size))
            (drop (call $fd_write (i32.const 1) (i32.const 0) (i32.const 1) (i32.const 8))))
          (func $send (param $at i32)
            (call $write (local.get $at) (i32.add (i32.load (local.get $at)) (i32.const 4))))
          (func $sized (param $at i32) (param $size i32)
            (i32.store (i32.const 16) (local.get $size))
            (call $write (i32.const 16) (i32.const 4))
            (call $write (local.get $at) (local.get $size)))
          ;; The place after the first ~ in the message, or 0.
          (func $act (param $size i32) (result i32)
            (local $at i32)
            (loop $on
              (if (i32.ge_u (local.get $at) (local.get $size)) (then (return (i32.const 0))))
              (local.set $at (i32.add (local.get $at) (i32.const 1)))
              (br_if $on (i32.ne
                (i32.load8_u (i32.add (i32.const 65539) (local.get $at))) (i32.const 126))))
            (i32.add (i32.const 65540) (local.get $at)))
          (func $command (param $size i32)
            (local $act i32) (local $letter i32) (local $call i32) (local $length i32)
            (local.set $act (call $act (local.get $size)))
            (local.set $letter (i32.load8_u (local.get $act)))
            (local.set $call (i32.add (local.get $act) (i32.const {call})))
            ;; After it there is only the end of the body, and a query without anything.
            (local.set $length
              (i32.sub (i32.add (i32.const 65534) (local.get $size)) (local.get $call)))
            (if (i32.eq (local.get $letter) (i32.const 99)) (then (unreachable)))
            (if (i32.eq (local.get $letter) (i32.const 97)) (then
              (call $sized (local.get $call) (local.get $length)) (return)))
            (if (i32.eq (local.get $letter) (i32.const 104)) (then
              (call $sized (local.get $call) (local.get $length))
              (drop (call $read (global.get $answer)))
              (call $send (global.get $answer)) (return)))
            (if (i32.eq (local.get $letter) (i32.const 101)) (then (global.set $open (i32.const 0))))
            (call $send (i32.const {null})))
          (func (export "_start")
            (local $size i32) (local $letter i32)
            (loop $next
              (local.set $size (call $read (global.get $in)))
              (if (i32.eqz (local.get $size)) (then (return)))
              (local.set $letter (i32.load8_u (i32.const {method_at})))
              (block $done
                (if (i32.eq (local.get $letter) (i32.const 99)) (then
                  (if (i32.eq (i32.load8_u (call $act (local.get $size))) (i32.const 99))
                    (then (unreachable)))
                  (global.set $open (i32.const 1))
                  (call $send (i32.const {created})) (br $done)))
                (if (i32.eq (local.get $letter) (i32.const 108)) (then
                  (call $send (select (i32.const {listed}) (i32.const {nothing}) (global.get $open)))
                  (br $done)))
                (if (i32.eq (local.get $letter) (i32.const 103)) (then
                  (i32.store (i32.const 16) (i32.add (local.get $size) (i32.const {around})))
                  (call $write (i32.const 16) (i32.const 4))
                  (call $write (i32.const {start}) (i32.const {start_length}))
                  (call $write (i32.const 65540) (local.get $size))
                  (i32.store8 (i32.const 20) (i32.const 125))
                  (call $write (i32.const 20) (i32.const 1)) (br $done)))
                ;; handleCommand, and not hasActiveRooms
                (if (i32.and (i32.eq (local.get $letter) (i32.const 104))
                    (i32.eq (i32.load8_u (i32.const {third})) (i32.const 110))) (then
                  (call $command (local.get $size)) (br $done)))
                (call $send (i32.const {null})))
              (br $next))))"#,
        method_at = 65540 + method,
        third = 65540 + method + 2,
        around = start_length + 1,
    );
    wat::parse_str(text).unwrap()
}

fn framed(text: &str) -> Vec<u8> {
    let length = u32::try_from(text.len()).unwrap().to_le_bytes();
    [&length, text.as_bytes()].concat()
}

/// Files of a package.
pub type Files = Vec<(&'static str, Vec<u8>)>;

/// What is in the package of the game.
pub fn files() -> Files {
    vec![
        ("server.wasm", module()),
        ("web/index.html", b"<!doctype html>".to_vec()),
        ("web/app.js", b"play()".to_vec()),
        ("web/strict.mjs", b"'use strict'; play()".to_vec()),
        ("web/icon.webp", b"icon".to_vec()),
        ("web/cover.webp", b"cover".to_vec()),
    ]
}

/// A `.tar.gz`, with the file modes and owners left out.
pub fn pack(files: &Files) -> Vec<u8> {
    let mut archive = Vec::new();
    for (name, content) in files {
        let mut header = [0_u8; 512];
        header[..name.len()].copy_from_slice(name.as_bytes());
        header[124..135].copy_from_slice(format!("{:011o}", content.len()).as_bytes());
        header[156] = b'0';
        header[148..156].fill(b' ');
        let sum: u32 = header.iter().map(|byte| u32::from(*byte)).sum();
        header[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
        archive.extend(header);
        archive.extend(content);
        archive.resize(archive.len().next_multiple_of(512), 0);
    }
    archive.resize(archive.len() + 1024, 0);

    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(&archive).unwrap();
    encoder.finish().unwrap()
}

/// The SHA-256 of something, as text.
pub fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::new(), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        })
}

/// Where games are published. Every file has an `ETag`.
#[derive(Clone)]
pub struct Publisher {
    address: SocketAddr,
    published: Arc<Mutex<Published>>,
}

#[derive(Default)]
struct Published {
    files: HashMap<String, Vec<u8>>,
    /// Paths and statuses of the answers.
    answers: Vec<(String, u16)>,
}

impl Publisher {
    pub async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let publisher = Self {
            address: listener.local_addr().unwrap(),
            published: Arc::default(),
        };
        let service = Router::new().fallback(answer).with_state(publisher.clone());
        tokio::spawn(async move { axum::serve(listener, service).await });
        publisher
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.address)
    }

    pub fn put(&self, path: &str, content: Vec<u8>) {
        let mut published = self.published.lock().unwrap();
        published.files.insert(path.to_owned(), content);
    }

    /// The answers since the last time.
    pub fn answers(&self) -> Vec<(String, u16)> {
        std::mem::take(&mut self.published.lock().unwrap().answers)
    }

    /// Publishes a version of the game, with `changes` to its manifest. Returns the
    /// address of the manifest.
    pub fn publish(&self, changes: &Value) -> String {
        self.publish_files(changes, &files())
    }

    pub fn publish_files(&self, changes: &Value, files: &Files) -> String {
        let manifest = self.manifest(changes, files);
        let path = format!("/{}.json", manifest["id"].as_str().unwrap());
        self.put(&path, manifest.to_string().into_bytes());
        self.url(&path)
    }

    /// Puts a package where the manifest says, and returns the manifest.
    pub fn manifest(&self, changes: &Value, files: &Files) -> Value {
        let mut manifest = json!({
            "schemaVersion": 1, "apiVersion": 2,
            "id": "dice", "name": "Dice", "version": "1.0.0",
            "description": "Roll them.", "author": "alice", "license": "MIT",
            "permissions": ["voice.presence", "profiles.read", "ranking.read", "ranking.write"],
            "minPlayers": 1, "maxPlayers": 4,
            "capabilities": { "ranking": true },
            "entry": {
                "server": "server.wasm", "client": "web/index.html",
                "icon": "web/icon.webp", "cover": "web/cover.webp",
            },
        });
        merge(&mut manifest, changes);

        let package = pack(files);
        let path = format!(
            "/{}-{}.tar.gz",
            manifest["id"].as_str().unwrap(),
            manifest["version"].as_str().unwrap()
        );
        let mut bundle = json!({
            "url": self.url(&path),
            "sha256": hash(&package),
            "sizeBytes": package.len(),
        });
        merge(&mut bundle, &manifest["bundle"]);
        manifest["bundle"] = bundle;
        self.put(&path, package);
        manifest
    }
}

fn merge(value: &mut Value, changes: &Value) {
    for (name, change) in changes.as_object().into_iter().flatten() {
        value[name] = change.clone();
    }
}

async fn answer(State(source): State<Publisher>, uri: Uri, headers: HeaderMap) -> Response {
    let mut published = source.published.lock().unwrap();
    let (status, response) = match published.files.get(uri.path()) {
        None => (404, StatusCode::NOT_FOUND.into_response()),
        Some(file) => {
            let etag = format!("\"{}\"", hash(file));
            let known = headers.get(header::IF_NONE_MATCH);
            if known.is_some_and(|known| known.as_bytes() == etag.as_bytes()) {
                (304, StatusCode::NOT_MODIFIED.into_response())
            } else {
                (200, ([(header::ETAG, etag)], file.clone()).into_response())
            }
        }
    };
    published.answers.push((uri.path().to_owned(), status));
    response
}
