//! Files on their way to the server and back. Both can be left at any time by dropping
//! what is awaited, and go on later from where they were.
//! See `docs/systems/uploads.md`, "Uploading (tus)".

#[cfg(target_arch = "wasm32")]
mod handles;
#[cfg(not(target_arch = "wasm32"))]
#[path = "computer.rs"]
mod here;
#[cfg(target_arch = "wasm32")]
#[path = "page.rs"]
mod here;

use std::{
    io,
    time::{Duration, UNIX_EPOCH},
};

use base64::{Engine as _, prelude::BASE64_STANDARD};
use reqwest::{
    Method, Response,
    header::{CONTENT_LENGTH, CONTENT_RANGE, HeaderMap, LOCATION},
};
use serde::{Deserialize, Serialize};
use veyvox_protocol::Attachment;

pub use self::here::{Content, Place, download, forget_download};
use crate::{
    api::{Api, Failure, PATIENCE},
    time::sleep,
};

/// What is sent at once: small enough for every proxy that somebody puts before a server.
const PART: u64 = 5 * 1024 * 1024;
/// How long to wait before each attempt that follows one that got nowhere.
const RETRIES: [Duration; 5] = [
    Duration::ZERO,
    Duration::from_secs(1),
    Duration::from_secs(3),
    Duration::from_secs(5),
    Duration::from_secs(10),
];
/// Without a byte for this long nobody is there any more. The server waits as long.
const SILENCE: Duration = Duration::from_secs(60);
/// The last part is answered when the server looked at the file, which it does with videos.
const LAST_ANSWER: Duration = Duration::from_secs(120);
const TUS: &str = "Tus-Resumable";
const TUS_VERSION: &str = "1.0.0";
const PART_TYPE: &str = "application/offset+octet-stream";

/// Something to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outbound {
    /// What it is called.
    pub name: String,
    /// How many bytes it has.
    pub size: u64,
    /// Its bytes.
    pub content: Content,
}

/// Where an upload goes on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ticket {
    path: String,
    /// The server forgets it then, in milliseconds since 1970.
    expires_at: i64,
}

/// Something that happened to a file on its way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// The server knows about it. With this it goes on.
    Known(Ticket),
    /// So many of its bytes are there.
    Moved(u64),
}

/// Why a file did not arrive.
#[derive(Debug, thiserror::Error)]
pub enum NotMoved {
    /// The server said no, or nothing at all.
    #[error(transparent)]
    Asked(#[from] Failure),
    /// The file on this computer cannot be read or written, or is another one now.
    #[error("the file on this computer cannot be used")]
    Here(#[from] io::Error),
}

/// Sends a file. Goes on from `ticket` if the server still has what was sent with it.
/// What fails for a while is tried again.
///
/// # Errors
///
/// [`NotMoved::Asked`] if the server does not want it or cannot be reached for long,
/// [`NotMoved::Here`] if the file changed or is gone.
pub async fn upload(
    api: &Api,
    file: &Outbound,
    ticket: Option<Ticket>,
    now_ms: i64,
    mut say: impl FnMut(Step),
) -> Result<Attachment, NotMoved> {
    if file.content.length().await? != file.size {
        return Err(io::Error::from(io::ErrorKind::InvalidData).into());
    }

    let mut upload = Upload {
        api,
        file,
        ticket: ticket.filter(|ticket| ticket.expires_at > now_ms),
        reached: 0,
    };
    let mut tries = 0;
    loop {
        let before = upload.reached;
        let failure = match upload.go_on(&mut say).await {
            Ok(attachment) => return Ok(attachment),
            Err(NotMoved::Asked(failure)) => failure,
            Err(failure) => return Err(failure),
        };
        if upload.reached > before {
            tries = 0;
        }
        let wait = failure.worth_repeating().or_else(|| {
            // Another request still has it, such as the one before this.
            let is_busy = matches!(&failure, Failure::Refused(refusal) if refusal.status == 409);
            is_busy.then_some(Duration::ZERO)
        });
        let (Some(wait), Some(pause)) = (wait, RETRIES.get(tries)) else {
            return Err(failure.into());
        };
        tries += 1;
        sleep(wait.max(*pause)).await;
    }
}

/// Sends a picture for an account and answers with its name at the server.
///
/// # Errors
///
/// As for [`upload`].
pub async fn upload_picture(api: &Api, name: &str, bytes: Vec<u8>) -> Result<String, NotMoved> {
    let file = Outbound {
        name: name.to_owned(),
        size: bytes.len() as u64,
        content: Content::Bytes(bytes.into()),
    };
    let attachment = upload(api, &file, None, 0, |_| {}).await?;
    Ok(attachment.filename)
}

/// Tells the server that the rest of a file does not come.
///
/// # Errors
///
/// Fails if the server cannot be asked. It then notices by itself, later.
pub async fn give_up(api: &Api, ticket: &Ticket) -> Result<(), Failure> {
    let request = api.request(Method::DELETE, &ticket.path);
    let request = request.header(TUS, TUS_VERSION).timeout(PATIENCE);
    Api::answered(request).await.map(drop)
}

struct Upload<'a> {
    api: &'a Api,
    file: &'a Outbound,
    ticket: Option<Ticket>,
    /// The most that ever arrived.
    reached: u64,
}

impl Upload<'_> {
    async fn go_on(&mut self, say: &mut impl FnMut(Step)) -> Result<Attachment, NotMoved> {
        let (ticket, mut offset) = match self.resume().await? {
            Some(at) => at,
            None => match self.announce().await? {
                Begun::Whole(attachment) => return Ok(attachment),
                Begun::Part(ticket) => {
                    self.ticket = Some(ticket.clone());
                    say(Step::Known(ticket.clone()));
                    (ticket, 0)
                }
            },
        };
        say(Step::Moved(offset));
        loop {
            let to = self.file.size.min(offset + PART);
            let arrived = self.send(&ticket.path, offset, to, say).await?;
            self.reached = self.reached.max(to);
            match arrived {
                Arrived::Whole(attachment) => return Ok(*attachment),
                Arrived::Until(place) if place < self.file.size => offset = place,
                Arrived::Until(_) => return Err(Failure::Unreadable.into()),
            }
        }
    }

    /// How far the server has it, if it does.
    async fn resume(&mut self) -> Result<Option<(Ticket, u64)>, Failure> {
        let Some(ticket) = &self.ticket else {
            return Ok(None);
        };
        let request = self.api.request(Method::HEAD, &ticket.path);
        let request = request.header(TUS, TUS_VERSION).timeout(PATIENCE);
        match Api::answered(request).await {
            Ok(answer) => {
                let offset = number(answer.headers(), "Upload-Offset");
                let offset = offset.filter(|offset| *offset < self.file.size);
                if let Some(offset) = offset {
                    return Ok(Some((ticket.clone(), offset)));
                }
            }
            // Expired, or never finished: it has to be sent again.
            Err(Failure::Refused(refusal)) if refusal.status == 404 => {}
            Err(failure) => return Err(failure),
        }
        self.ticket = None;
        Ok(None)
    }

    async fn announce(&self) -> Result<Begun, Failure> {
        let name = BASE64_STANDARD.encode(&self.file.name);
        let request = self
            .api
            .request(Method::POST, "/files")
            .header(TUS, TUS_VERSION)
            .header("Upload-Length", self.file.size)
            .header("Upload-Metadata", format!("filename {name}"))
            .header(CONTENT_LENGTH, 0)
            .timeout(PATIENCE);
        let answer = Api::answered(request).await?;
        if self.file.size == 0 {
            return attachment(answer).await.map(Begun::Whole);
        }
        ticket(answer.headers()).map(Begun::Part)
    }
}

/// What the server says to a part.
enum Arrived {
    Whole(Box<Attachment>),
    /// It has this many bytes.
    Until(u64),
}

impl Arrived {
    fn read(status: u16, offset: Option<u64>, text: &[u8]) -> Result<Self, Failure> {
        if status == 200 {
            let attachment = serde_json::from_slice(text).map_err(|_| Failure::Unreadable)?;
            return Ok(Self::Whole(attachment));
        }
        offset.map(Self::Until).ok_or(Failure::Unreadable)
    }
}

enum Begun {
    Part(Ticket),
    /// An empty file is there at once.
    Whole(Attachment),
}

async fn attachment(answer: Response) -> Result<Attachment, Failure> {
    let text = answer.bytes().await.map_err(|_| Failure::Unreachable)?;
    serde_json::from_slice(&text).map_err(|_| Failure::Unreadable)
}

fn number(headers: &HeaderMap, name: &str) -> Option<u64> {
    headers.get(name)?.to_str().ok()?.parse().ok()
}

/// Where to send the parts. The server says it without its own address, and nothing else is
/// taken: the session must not go anywhere else.
fn ticket(headers: &HeaderMap) -> Result<Ticket, Failure> {
    let text = |name: &str| headers.get(name).and_then(|value| value.to_str().ok());
    let id = text(LOCATION.as_str())
        .and_then(|path| path.strip_prefix("/api/files/"))
        .filter(|id| {
            let is_plain = |letter: char| letter.is_ascii_alphanumeric() || "-_".contains(letter);
            !id.is_empty() && id.chars().all(is_plain)
        });
    let expires_at = text("Upload-Expires")
        .and_then(|date| httpdate::parse_http_date(date).ok())
        .and_then(|date| date.duration_since(UNIX_EPOCH).ok())
        .and_then(|since| i64::try_from(since.as_millis()).ok());
    match (id, expires_at) {
        (Some(id), Some(expires_at)) => Ok(Ticket {
            path: format!("/files/{id}"),
            expires_at,
        }),
        _ => Err(Failure::Unreadable),
    }
}

fn starts_at(answer: &Response, offset: u64) -> bool {
    let range = answer.headers().get(CONTENT_RANGE);
    range
        .and_then(|range| {
            range
                .to_str()
                .ok()?
                .strip_prefix("bytes ")?
                .split('-')
                .next()
        })
        .and_then(|start| start.parse().ok())
        == Some(offset)
}

/// What a browser says went wrong.
#[cfg(target_arch = "wasm32")]
fn broken(error: &wasm_bindgen::JsValue) -> io::Error {
    io::Error::other(format!("{error:?}"))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn headers(location: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("Location", location.parse().unwrap());
        let date = "Thu, 01 Jan 1970 00:00:10 GMT";
        headers.insert("Upload-Expires", date.parse().unwrap());
        headers
    }

    #[test]
    fn the_server_says_where_the_parts_go() {
        let ticket = ticket(&headers("/api/files/ab-1_2")).unwrap();
        assert_eq!(ticket.path, "/files/ab-1_2");
        assert_eq!(ticket.expires_at, 10_000);
    }

    #[rstest]
    #[case("https://example.org/api/files/a")]
    #[case("//example.org/api/files/a")]
    #[case("/api/files/")]
    #[case("/api/files/../messages/1")]
    #[case("/api/files/a?b=c")]
    fn parts_go_nowhere_else(#[case] location: &str) {
        assert!(ticket(&headers(location)).is_err());
    }
}
