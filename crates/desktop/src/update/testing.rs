//! A place with releases on this computer, for tests.

use std::{collections::HashMap, sync::Arc};

use parking_lot::Mutex;
use reqwest::Url;
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::{TcpListener, TcpStream},
};
use veyvox_update::{Key, MANIFEST, Manifest, Package, SIGNATURE, Signer};

/// How a file is given to who asks for it.
#[derive(Debug, Clone)]
pub(crate) enum Answer {
    /// As a good server does, also from the middle on.
    File(Vec<u8>),
    /// The whole, also if somebody asks for the rest.
    WholeFile(Vec<u8>),
    /// Every answer ends after so many bytes, although it said that there are more.
    Broken(Vec<u8>, usize),
    /// Somewhere else.
    At(String),
    Status(u16),
    /// Takes the question and never says anything.
    Silence,
}

type Files = Arc<Mutex<HashMap<String, Answer>>>;
/// Paths, and from which byte on.
type Asked = Arc<Mutex<Vec<(String, Option<usize>)>>>;

/// The server. It is gone when the test is over.
pub(crate) struct Shop {
    pub(crate) address: Url,
    signer: Signer,
    files: Files,
    asked: Asked,
}

impl Shop {
    pub(crate) async fn open() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}/latest/", listener.local_addr().unwrap());
        let files = Files::default();
        let asked = Asked::default();
        let (shown, noted) = (Arc::clone(&files), Arc::clone(&asked));
        tokio::spawn(async move {
            while let Ok((visitor, _)) = listener.accept().await {
                tokio::spawn(serve(visitor, Arc::clone(&shown), Arc::clone(&noted)));
            }
        });
        Self {
            address: address.parse().unwrap(),
            signer: Signer::generate().unwrap(),
            files,
            asked,
        }
    }

    pub(crate) fn key(&self) -> Key {
        self.signer.key()
    }

    pub(crate) fn put(&self, name: &str, answer: Answer) {
        self.files.lock().insert(name.to_owned(), answer);
    }

    /// A release with this list, signed.
    pub(crate) fn publish(&self, version: &str, packages: Vec<Package>) {
        let version = version.parse().unwrap();
        let list = serde_json::to_vec(&Manifest { version, packages }).unwrap();
        let signature = self.signer.sign(&list);
        self.put(MANIFEST, Answer::File(list));
        self.put(SIGNATURE, Answer::File(signature.into_bytes()));
    }

    /// From which bytes on a file was asked for, each time.
    pub(crate) fn asked(&self, name: &str) -> Vec<Option<usize>> {
        let asked = self.asked.lock();
        let about = asked
            .iter()
            .filter(|(path, _)| path.ends_with(&format!("/{name}")));
        about.map(|(_, from)| *from).collect()
    }

    /// How often somebody asked for something in a folder.
    pub(crate) fn asked_in(&self, folder: &str) -> usize {
        let folder = format!("/{folder}/");
        let asked = self.asked.lock();
        asked
            .iter()
            .filter(|(path, _)| path.contains(&folder))
            .count()
    }
}

async fn serve(mut visitor: TcpStream, files: Files, asked: Asked) {
    let mut question = Vec::new();
    while !question.ends_with(b"\r\n\r\n") {
        let Ok(byte) = visitor.read_u8().await else {
            return;
        };
        question.push(byte);
    }
    let question = String::from_utf8(question).unwrap().to_lowercase();
    let path = question.split(' ').nth(1).unwrap();
    let name = path.rsplit('/').next().unwrap().to_owned();
    let from: Option<usize> = question
        .split_once("range: bytes=")
        .and_then(|(_, range)| range.split_once('-')?.0.parse().ok());
    asked.lock().push((path.to_owned(), from));

    let answer = files.lock().get(&name).cloned();
    let (head, body) = match answer.unwrap_or(Answer::Status(404)) {
        Answer::File(file) => part(&file, from, usize::MAX),
        Answer::WholeFile(file) => part(&file, None, usize::MAX),
        Answer::Broken(file, most) => part(&file, from, most),
        Answer::At(address) => (
            format!("302 Found\r\nlocation: {address}\r\ncontent-length: 0"),
            Vec::new(),
        ),
        Answer::Silence => std::future::pending().await,
        Answer::Status(status) => (format!("{status} No\r\ncontent-length: 0"), Vec::new()),
    };
    let head = format!("HTTP/1.1 {head}\r\nconnection: close\r\n\r\n");
    // Whoever has heard enough goes away.
    let _ = visitor.write_all(head.as_bytes()).await;
    let _ = visitor.write_all(&body).await;
    let _ = visitor.shutdown().await;
}

fn part(file: &[u8], from: Option<usize>, most: usize) -> (String, Vec<u8>) {
    let first = from.unwrap_or(0);
    let Some(rest) = file.get(first..).filter(|rest| !rest.is_empty()) else {
        let head = "416 Range Not Satisfiable\r\ncontent-length: 0";
        return (head.to_owned(), Vec::new());
    };
    let status = match from {
        Some(first) => format!(
            "206 Partial Content\r\ncontent-range: bytes {first}-{}/{}",
            file.len() - 1,
            file.len()
        ),
        None => "200 OK".to_owned(),
    };
    let head = format!("{status}\r\ncontent-length: {}", rest.len());
    (head, rest[..rest.len().min(most)].to_vec())
}
