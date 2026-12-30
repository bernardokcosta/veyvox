//! Files on the disk of a computer.

use std::{
    io::{self, SeekFrom},
    path::{Path, PathBuf},
};

use bytes::Bytes;
use futures_util::{StreamExt as _, TryStreamExt as _, stream};
use reqwest::{
    Body, Method, Response, StatusCode,
    header::{CONTENT_LENGTH, CONTENT_TYPE, RANGE},
};
use serde::{Deserialize, Serialize};
use tokio::{
    fs::{File, OpenOptions},
    io::{AsyncReadExt as _, AsyncSeekExt as _, AsyncWriteExt as _, BufWriter},
    sync::mpsc,
    time::timeout,
};
use url::Url;

use super::{
    Arrived, LAST_ANSWER, NotMoved, PART_TYPE, SILENCE, Step, TUS, TUS_VERSION, Upload, starts_at,
};
use crate::api::{Api, Failure, PATIENCE};

/// What is read at once, and how often it is said how far it is.
const PIECE: usize = 64 * 1024;
/// What a file is called that is not whole yet.
const UNFINISHED: &str = "part";

/// Where a file is on the disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Place(PathBuf);

impl Place {
    /// What it is called.
    #[must_use]
    pub fn name(&self) -> Option<String> {
        let name = self.0.file_name()?;
        Some(name.to_string_lossy().into_owned())
    }

    /// Its path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl<T: Into<PathBuf>> From<T> for Place {
    fn from(path: T) -> Self {
        Self(path.into())
    }
}

/// Where the bytes of a file are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    /// On the disk.
    File(Place),
    /// Only here, such as a picture that was pasted.
    Bytes(Bytes),
}

impl Content {
    /// How many bytes it has now.
    pub(super) async fn length(&self) -> io::Result<u64> {
        match self {
            Self::File(place) => Ok(tokio::fs::metadata(place.path()).await?.len()),
            Self::Bytes(bytes) => Ok(bytes.len() as u64),
        }
    }

    /// A stretch of it, in pieces, and how far each reaches.
    async fn stretch(&self, from: u64, to: u64) -> io::Result<Pieces> {
        match self {
            Self::File(place) => {
                let mut file = File::open(place.path()).await?;
                file.seek(SeekFrom::Start(from)).await?;
                Ok(Pieces::File {
                    file,
                    left: to - from,
                })
            }
            Self::Bytes(bytes) => {
                let range = place(from)?..place(to)?;
                let missing = || io::Error::from(io::ErrorKind::UnexpectedEof);
                (bytes.len() >= range.end)
                    .then_some(())
                    .ok_or_else(missing)?;
                Ok(Pieces::Bytes(bytes.slice(range)))
            }
        }
    }
}

fn place(at: u64) -> io::Result<usize> {
    usize::try_from(at).map_err(io::Error::other)
}

enum Pieces {
    File { file: File, left: u64 },
    Bytes(Bytes),
}

impl Pieces {
    async fn next(&mut self) -> io::Result<Option<Bytes>> {
        match self {
            Self::File { left: 0, .. } => Ok(None),
            Self::File { file, left } => {
                let most = usize::try_from(*left).unwrap_or(PIECE).min(PIECE);
                let mut piece = vec![0; most];
                let read = file.read(&mut piece).await?;
                if read == 0 {
                    // It became shorter since it was announced.
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                piece.truncate(read);
                *left -= read as u64;
                Ok(Some(piece.into()))
            }
            Self::Bytes(bytes) if bytes.is_empty() => Ok(None),
            Self::Bytes(bytes) => Ok(Some(bytes.split_to(bytes.len().min(PIECE)))),
        }
    }
}

impl Upload<'_> {
    /// Sends a part of it.
    pub(super) async fn send(
        &self,
        path: &str,
        from: u64,
        to: u64,
        say: &mut impl FnMut(Step),
    ) -> Result<Arrived, NotMoved> {
        let mut pieces = self.file.content.stretch(from, to).await?;
        // The body is read by a task of the connection. What it needs is handed over here,
        // so that the file is only read as fast as it leaves.
        let (sender, waiting) = mpsc::channel::<Bytes>(2);
        let body = stream::unfold(waiting, |mut waiting| async move {
            let piece = waiting.recv().await?;
            Some((Ok::<_, io::Error>(piece), waiting))
        });
        let request = self
            .api
            .request(Method::PATCH, path)
            .header(TUS, TUS_VERSION)
            .header("Upload-Offset", from)
            .header(CONTENT_TYPE, PART_TYPE)
            .header(CONTENT_LENGTH, to - from)
            .body(Body::wrap_stream(body));

        let answer = Api::answered(request);
        tokio::pin!(answer);
        let mut offset = from;
        let mut feed = Some(sender);
        loop {
            let Some(sender) = &feed else {
                let patience = if to == self.file.size {
                    LAST_ANSWER
                } else {
                    SILENCE
                };
                let answer = timeout(patience, answer).await;
                let answer = answer.map_err(|_| Failure::Unreachable)??;
                return Ok(arrived(answer).await?);
            };
            let Some(piece) = pieces.next().await? else {
                // The body ends when nobody can add to it any more.
                feed = None;
                continue;
            };
            let length = piece.len() as u64;
            let is_taken = tokio::select! {
                // Refused before all of it was there.
                answer = &mut answer => return Ok(arrived(answer?).await?),
                taken = timeout(SILENCE, sender.send(piece)) => {
                    taken.map_err(|_| Failure::Unreachable)?.is_ok()
                }
            };
            if is_taken {
                offset += length;
                say(Step::Moved(offset));
            } else {
                // The connection does not want more. Its answer says why.
                feed = None;
            }
        }
    }
}

async fn arrived(answer: Response) -> Result<Arrived, Failure> {
    let status = answer.status().as_u16();
    let offset = super::number(answer.headers(), "Upload-Offset");
    let text = answer.bytes().await.map_err(|_| Failure::Unreachable)?;
    Arrived::read(status, offset, &text)
}

/// Saves what is at an address in a file. It only gets its name when it is whole; what
/// was there before is replaced. With `goes_on` it begins where the last attempt ended.
///
/// `say` hears how many bytes are there, and how many there will be if that is known.
///
/// # Errors
///
/// [`NotMoved::Asked`] if it cannot be had, [`NotMoved::Here`] if it cannot be written.
pub async fn download(
    http: &reqwest::Client,
    from: Url,
    to: &Place,
    goes_on: bool,
    mut say: impl FnMut(u64, Option<u64>),
) -> Result<(), NotMoved> {
    let to = to.path();
    let unfinished = unfinished(to);
    let mut has = 0;
    if goes_on && let Ok(about) = tokio::fs::metadata(&unfinished).await {
        has = about.len();
    }

    let mut request = http.get(from.clone());
    if has > 0 {
        request = request.header(RANGE, format!("bytes={has}-"));
    }
    let mut answer = timeout(PATIENCE, Api::answered(request)).await;
    if let Ok(Err(Failure::Refused(refusal))) = &answer
        && refusal.status == 416
    {
        // There is not that much of it. It is another file now.
        has = 0;
        answer = timeout(PATIENCE, Api::answered(http.get(from))).await;
    }
    let answer = answer.map_err(|_| Failure::Unreachable)??;
    if !(answer.status() == StatusCode::PARTIAL_CONTENT && starts_at(&answer, has)) {
        has = 0;
    }
    let total = answer.content_length().map(|rest| has + rest);

    let mut options = OpenOptions::new();
    let options = options.create(true).write(true).truncate(has == 0);
    let mut file = options.open(&unfinished).await?;
    file.seek(SeekFrom::Start(has)).await?;
    let mut file = BufWriter::with_capacity(PIECE, file);
    let mut pieces = answer.bytes_stream().map_err(|_| Failure::Unreachable);
    say(has, total);
    loop {
        let piece = match timeout(SILENCE, pieces.next()).await {
            Ok(Some(Ok(piece))) => piece,
            Ok(None) => break,
            Ok(Some(Err(_))) | Err(_) => {
                // What did arrive is there for the next attempt.
                file.flush().await?;
                return Err(Failure::Unreachable.into());
            }
        };
        file.write_all(&piece).await?;
        has += piece.len() as u64;
        say(has, total);
    }
    file.flush().await?;
    file.get_ref().sync_all().await?;
    drop(file);
    tokio::fs::rename(&unfinished, to).await?;
    Ok(())
}

/// Removes what is there of a file that does not come after all.
pub async fn forget_download(to: &Place) {
    // It may never have begun.
    let _ = tokio::fs::remove_file(unfinished(to.path())).await;
}

fn unfinished(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".");
    name.push(UNFINISHED);
    path.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unfinished_file_is_next_to_where_it_will_be() {
        let path = unfinished(Path::new("a/b.tar.gz"));
        assert_eq!(path, Path::new("a/b.tar.gz.part"));
    }
}
