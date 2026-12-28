//! Files on their way here. They come in parts, so that a connection that breaks
//! costs only the part that was on its way.
//!
//! An upload is two files in a directory of its own until it is whole: what has
//! arrived, and a [`Ticket`] with what was announced. How much has arrived is the
//! size of the first, so nothing has to be kept in step with it, and an upload goes
//! on after the server was restarted.

mod finish;
mod staging;
mod turns;

use std::time::Duration;

use bytes::Bytes;
use futures_util::{Stream, StreamExt as _};
use tokio::{
    io::{AsyncWriteExt as _, BufWriter},
    time::timeout,
};
use veyvox_domain::ids::UserId;
use veyvox_protocol::{Attachment, ErrorCode};

pub use self::staging::UploadId;
pub(crate) use self::staging::{Staging, Unfinished};
use self::{staging::Ticket, turns::Turns};
use crate::{App, Failure, Refusal, Result, clock, limits::Limit};

/// How long a part may take to go on before the connection counts as broken.
const SILENCE: Duration = Duration::from_mins(1);
/// What is collected before it is written.
const BUFFER: usize = 256 * 1024;
/// How much of a refused part is still read, and for how long.
const MAX_DISCARDED: usize = 16 * 1024 * 1024;
const DISCARDING: Duration = Duration::from_secs(10);
const MEBIBYTE: u64 = 1024 * 1024;
/// As much of a name as is kept.
const MAX_NAME: usize = 255;

/// Uploads that are not whole.
pub(crate) struct Uploads {
    pub(crate) staging: Staging,
    turns: Turns,
    creations: Limit<UserId>,
    parts: Limit<UserId>,
}

impl Uploads {
    pub(crate) fn new(staging: Staging) -> Self {
        Self {
            staging,
            turns: Turns::default(),
            creations: Limit::new(30, 0.5),
            parts: Limit::new(1000, 1000.0 / 60.0),
        }
    }
}

/// The refusal of something with more than `most` bytes.
pub(crate) fn too_large(most: u64) -> Refusal {
    Refusal::new(ErrorCode::FileTooLarge).with("max", megabytes(most))
}

/// A limit as people are told about it.
pub(crate) fn megabytes(bytes: u64) -> u64 {
    (bytes / MEBIBYTE).max(1)
}

/// What somebody wants to upload.
#[derive(Debug, Clone)]
pub struct Announcement {
    /// Its size in bytes.
    pub length: u64,
    /// What it is called where it comes from.
    pub name: String,
    /// Everything the client said about it, to be told again.
    pub metadata: String,
}

/// How far an upload is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Progress {
    /// Which one.
    pub id: UploadId,
    /// How many bytes are here.
    pub offset: u64,
    /// How many there will be.
    pub length: u64,
    /// What was said about it.
    pub metadata: String,
    /// When it is given up, in milliseconds since 1970.
    pub expires_at: i64,
}

/// What a part of an upload led to.
#[derive(Debug, Clone, PartialEq)]
pub enum Received {
    /// More is to come.
    Part(Progress),
    /// It was the last. The file can be sent with a message.
    Whole {
        /// What was made of it.
        attachment: Box<Attachment>,
        /// How many bytes arrived.
        length: u64,
    },
}

impl App {
    /// The largest file, in bytes: what admins decided, or the operator.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be read.
    pub async fn max_upload_size(&self) -> Result<u64> {
        let decided: Option<i64> = self
            .store
            .read(|connection| {
                connection
                    .query_row(
                        "SELECT max_upload_size_bytes FROM instance_settings",
                        [],
                        |row| row.get(0),
                    )
                    .map_err(Failure::from)
            })
            .await?;

        Ok(decided
            .and_then(|size| u64::try_from(size).ok())
            .unwrap_or(self.settings.max_upload_size))
    }

    /// Makes room for a file.
    ///
    /// # Errors
    ///
    /// Refuses a file without a name with `validation_failed`, one that is too large
    /// with `file_too_large`, and too many of them with `rate_limited`.
    pub async fn begin_upload(
        &self,
        user_id: UserId,
        announcement: Announcement,
    ) -> Result<Progress> {
        self.uploads.creations.take(user_id)?;
        let name = readable_name(&announcement.name);
        if name.is_empty() {
            return Err(ErrorCode::ValidationFailed.into());
        }
        let most = self.max_upload_size().await?;
        if announcement.length > most {
            return Err(too_large(most).into());
        }

        let ticket = Ticket {
            user_id,
            length: announcement.length,
            name,
            metadata: announcement.metadata,
            created_at: clock::now(),
        };
        let id = UploadId::random();
        self.uploads.staging.create(&id, &ticket).await?;
        Ok(self.progress(id, &ticket, 0))
    }

    /// How far somebody's upload is. A part that is still on its way is not waited
    /// for: whoever asks has lost the connection it came over.
    ///
    /// # Errors
    ///
    /// Refuses with `file_not_found`, `forbidden` or `upload_conflict`.
    pub async fn upload_progress(&self, user_id: UserId, id: UploadId) -> Result<Progress> {
        let _turn = self.uploads.turns.take(&id).await?;
        let ticket = self.ticket_for(user_id, &id).await?;
        let offset = self.uploads.staging.length(&id).await?;

        // The server stopped after the last part and before the end. Nobody would send
        // another part, so it has to come again.
        if offset == ticket.length {
            return Err(ErrorCode::FileNotFound.into());
        }
        Ok(self.progress(id, &ticket, offset))
    }

    /// Takes a part of an upload, which continues at `offset`. It goes on when whoever
    /// sends it hangs up: what has arrived stays.
    ///
    /// # Errors
    ///
    /// Refuses with `file_not_found` or `forbidden`, with `upload_conflict` if it does
    /// not continue where the last one ended or another one came meanwhile, and with
    /// `file_too_large` if it is more than was announced.
    pub async fn receive_upload<E: Send + 'static>(
        &self,
        user_id: UserId,
        id: UploadId,
        offset: u64,
        part: impl Stream<Item = Result<Bytes, E>> + Send + Unpin + 'static,
    ) -> Result<Received> {
        let (app, mut part) = (self.clone(), part);
        tokio::spawn(async move {
            let received = app.receive(user_id, id, offset, &mut part).await;
            if received.is_err() {
                discard(&mut part).await;
            }
            received
        })
        .await
        .map_err(|error| Failure::Broken(format!("an upload: {error}")))?
    }

    async fn receive<E>(
        &self,
        user_id: UserId,
        id: UploadId,
        offset: u64,
        part: &mut (impl Stream<Item = Result<Bytes, E>> + Unpin),
    ) -> Result<Received> {
        self.uploads.parts.take(user_id)?;
        let mut turn = self.uploads.turns.take(&id).await?;
        let ticket = self.ticket_for(user_id, &id).await?;
        let staging = &self.uploads.staging;
        if staging.length(&id).await? != offset {
            return Err(ErrorCode::UploadConflict.into());
        }

        let mut file = BufWriter::with_capacity(BUFFER, staging.append(&id).await?);
        let mut arrived = offset;
        let end = loop {
            let bytes = tokio::select! {
                biased;
                () = turn.wanted_by_others() => break Err(ErrorCode::UploadConflict),
                next = timeout(SILENCE, part.next()) => match next {
                    Ok(Some(Ok(bytes))) => bytes,
                    Ok(Some(Err(_)) | None) | Err(_) => break Ok(()),
                },
            };

            let length = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
            if length > ticket.length - arrived {
                break Err(ErrorCode::ValidationFailed);
            }
            file.write_all(&bytes).await.map_err(broken)?;
            arrived += length;
        };
        file.flush().await.map_err(broken)?;
        file.get_ref().sync_data().await.map_err(broken)?;
        drop(file);

        if arrived == ticket.length {
            let attachment = Box::new(self.finish_upload(&id, ticket).await?);
            return Ok(Received::Whole {
                attachment,
                length: arrived,
            });
        }
        end?;
        Ok(Received::Part(self.progress(id, &ticket, arrived)))
    }

    /// Gives up an upload.
    ///
    /// # Errors
    ///
    /// Refuses with `file_not_found`, `forbidden` or `upload_conflict`.
    pub async fn cancel_upload(&self, user_id: UserId, id: UploadId) -> Result<()> {
        let _turn = self.uploads.turns.take(&id).await?;
        self.ticket_for(user_id, &id).await?;
        self.uploads.staging.remove(&id).await;
        Ok(())
    }

    /// Gives up uploads nobody went on with for too long. Returns what it deleted.
    ///
    /// # Errors
    ///
    /// Fails if the directory cannot be read.
    pub async fn remove_expired_uploads(&self) -> Result<Vec<Unfinished>> {
        let oldest = clock::now() - self.settings.upload_lifetime_ms;
        let mut removed = Vec::new();

        for upload in self.uploads.staging.list().await? {
            let since = upload.created_at.unwrap_or(upload.modified_at);
            if since < oldest && self.remove_unfinished(&upload).await {
                removed.push(upload);
            }
        }
        Ok(removed)
    }

    /// Deletes what there is of an upload, unless a part of it is on its way.
    pub(crate) async fn remove_unfinished(&self, upload: &Unfinished) -> bool {
        let turn = match &upload.id {
            Some(id) => match self.uploads.turns.try_take(id) {
                Some(turn) => Some(turn),
                None => return false,
            },
            None => None,
        };
        self.uploads.staging.remove_files(&upload.files).await;
        drop(turn);
        true
    }

    /// What was announced, for whoever announced it.
    async fn ticket_for(&self, user_id: UserId, id: &UploadId) -> Result<Ticket> {
        let ticket = self
            .uploads
            .staging
            .ticket(id)
            .await?
            .ok_or(ErrorCode::FileNotFound)?;
        if ticket.user_id != user_id {
            return Err(ErrorCode::Forbidden.into());
        }

        if self.expires_at(&ticket) <= clock::now() {
            self.uploads.staging.remove(id).await;
            return Err(ErrorCode::FileNotFound.into());
        }
        Ok(ticket)
    }

    fn progress(&self, id: UploadId, ticket: &Ticket, offset: u64) -> Progress {
        Progress {
            id,
            offset,
            length: ticket.length,
            metadata: ticket.metadata.clone(),
            expires_at: self.expires_at(ticket),
        }
    }

    fn expires_at(&self, ticket: &Ticket) -> i64 {
        ticket.created_at + self.settings.upload_lifetime_ms
    }
}

/// Reads what is left of a part that was refused. Somebody who is still sending does not
/// hear an answer when the connection closes under them.
async fn discard<E>(part: &mut (impl Stream<Item = Result<Bytes, E>> + Unpin)) {
    let read = async {
        let mut left = MAX_DISCARDED;
        while let Some(Ok(bytes)) = part.next().await {
            left = left.saturating_sub(bytes.len());
            if left == 0 {
                break;
            }
        }
    };
    let _ = timeout(DISCARDING, read).await;
}

/// The name of a file without the directories before it and without what cannot be
/// shown.
fn readable_name(name: &str) -> String {
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let name: String = name
        .chars()
        .filter(|character| !character.is_control())
        .take(MAX_NAME)
        .collect();
    name.trim().to_owned()
}

#[expect(clippy::needless_pass_by_value, reason = "map_err passes it so")]
fn broken(error: std::io::Error) -> Failure {
    Failure::Broken(format!("an upload cannot be stored: {error}"))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case("a.png", "a.png")]
    #[case("../../etc/passwd", "passwd")]
    #[case("C:\\pictures\\a b.png", "a b.png")]
    #[case(" a\n.png ", "a.png")]
    #[case("a/", "")]
    fn a_name_is_only_the_last_part_of_a_path(#[case] name: &str, #[case] expected: &str) {
        assert_eq!(readable_name(name), expected);
    }
}
