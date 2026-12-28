//! Requests that are not JSON.

use std::{io::Cursor, net::SocketAddr};

use base64::{Engine as _, prelude::BASE64_STANDARD};
use image::{DynamicImage, ImageFormat, RgbaImage};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _},
    net::TcpStream,
};

use crate::common::{Person, TestServer};

/// The size of a part, as the web client sends them, is larger. The rules are the same.
const PART: &str = "application/offset+octet-stream";

/// An answer with its body as it came.
#[derive(Debug)]
pub struct RawAnswer {
    pub status: u16,
    pub head: String,
    pub body: Vec<u8>,
}

impl RawAnswer {
    /// The value of a header, whatever its case. Its name is lowercase.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().skip(1).find_map(|line| {
            let (key, value) = line.split_once(": ")?;
            key.eq_ignore_ascii_case(name).then_some(value)
        })
    }

    #[track_caller]
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|_| panic!("no JSON: {self:?}"))
    }

    #[track_caller]
    pub fn refusal(&self) -> (u16, String) {
        assert!(self.status >= 400, "not refused: {self:?}");
        let code = self.json()["code"].as_str().unwrap_or_default().to_owned();
        (self.status, code)
    }
}

/// The start of a request.
pub fn head(method: &str, path: &str, headers: &[(&str, &str)], length: usize) -> String {
    let headers = headers.iter().fold(String::new(), |head, (name, value)| {
        head + name + ": " + value + "\r\n"
    });
    format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n{headers}Content-Length: {length}\r\n\r\n"
    )
}

/// One request over a connection of its own.
pub async fn send(
    address: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> RawAnswer {
    let mut stream = TcpStream::connect(address).await.unwrap();
    let head = head(method, path, headers, body.len());
    stream.write_all(head.as_bytes()).await.unwrap();
    // Whoever refuses a body may not read it to its end.
    let _ = stream.write_all(body).await;
    read(stream).await
}

/// The answer that is still to come.
pub async fn read(mut stream: TcpStream) -> RawAnswer {
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.unwrap();

    let end = bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .unwrap();
    let head = String::from_utf8(bytes[..end].to_vec()).unwrap();
    RawAnswer {
        status: head.split(' ').nth(1).unwrap().parse().unwrap(),
        head,
        body: bytes[end + 4..].to_vec(),
    }
}

/// Asks for a file.
pub async fn fetch(server: &TestServer, path: &str) -> RawAnswer {
    send(server.address, "GET", path, &[], &[]).await
}

/// What a client says about a file.
pub fn named(name: &str) -> String {
    format!("filename {}", BASE64_STANDARD.encode(name))
}

impl Person {
    /// A request of the upload protocol.
    pub async fn tus(
        &self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> RawAnswer {
        let token = format!("Bearer {}", self.token);
        let own = [
            ("Authorization", token.as_str()),
            ("Tus-Resumable", "1.0.0"),
        ];
        send(self.address, method, path, &[&own, headers].concat(), body).await
    }

    /// Announces a file. Returns where to send it.
    pub async fn announce(&self, name: &str, length: usize) -> String {
        let (length, metadata) = (length.to_string(), named(name));
        let answer = self
            .tus(
                "POST",
                "/api/files",
                &[("Upload-Length", &length), ("Upload-Metadata", &metadata)],
                &[],
            )
            .await;
        assert_eq!(answer.status, 201, "{answer:?}");
        answer.header("location").unwrap().to_owned()
    }

    /// Sends a part of a file.
    pub async fn part(&self, location: &str, offset: usize, bytes: &[u8]) -> RawAnswer {
        self.tus(
            "PATCH",
            location,
            &[
                ("Upload-Offset", &offset.to_string()),
                ("Content-Type", PART),
            ],
            bytes,
        )
        .await
    }

    /// Uploads a whole file. Returns the attachment.
    pub async fn upload(&self, name: &str, bytes: &[u8]) -> Value {
        let location = self.announce(name, bytes.len()).await;
        let answer = self.part(&location, 0, bytes).await;
        assert_eq!(answer.status, 200, "{answer:?}");
        answer.json()
    }
}

/// A picture of this size in this format.
pub fn picture(width: u32, height: u32, format: ImageFormat) -> Vec<u8> {
    let pixels = RgbaImage::from_fn(width, height, |x, y| {
        let [red, green] = [x % 256, y % 256].map(|value| u8::try_from(value).unwrap());
        image::Rgba([red, green, 77, 255])
    });
    let picture = DynamicImage::from(pixels);
    let picture = if format == ImageFormat::Jpeg {
        picture.to_rgb8().into()
    } else {
        picture
    };
    let mut bytes = Cursor::new(Vec::new());
    picture.write_to(&mut bytes, format).unwrap();
    bytes.into_inner()
}

/// How large a picture is.
pub fn size(bytes: &[u8]) -> (u32, u32) {
    image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .unwrap()
        .into_dimensions()
        .unwrap()
}

/// A new space of somebody and its text channel.
pub async fn home(owner: &Person) -> (String, String) {
    let space = owner
        .post("/api/spaces", &json!({ "name": "Home" }))
        .await
        .ok();
    let id = space["id"].as_str().unwrap().to_owned();
    let channels = owner.get(&format!("/api/spaces/{id}")).await.ok()["channels"].clone();
    let text = channels
        .as_array()
        .unwrap()
        .iter()
        .find(|channel| channel["type"] == "text")
        .unwrap();
    (id, text["id"].as_str().unwrap().to_owned())
}
