//! From the last part of an upload to a file that can be sent.

use std::path::Path;

use tokio::fs;
use veyvox_domain::ids::ItemId;
use veyvox_protocol::Attachment;

use super::{UploadId, broken, staging::Ticket};
use crate::{App, Failure, Result, clock, files, media};

/// The longest ending of a name that is kept.
const MAX_ENDING: usize = 16;

impl App {
    /// Makes the file of a whole upload. If that fails, nothing of it stays: whoever
    /// sent it starts again.
    pub(super) async fn finish_upload(&self, id: &UploadId, ticket: Ticket) -> Result<Attachment> {
        let staging = &self.uploads.staging;
        let from = staging.path(id);
        let small = from.with_extension("small");

        let finished = self.make_file(&from, &small, ticket).await;
        staging.remove(id).await;
        if finished.is_err() {
            staging.remove_files(&[small]).await;
        }
        finished
    }

    async fn make_file(&self, from: &Path, small: &Path, ticket: Ticket) -> Result<Attachment> {
        let id = self.ids.next(ItemId::new);
        let filename = format!("{id}{}", ending(&ticket.name));
        let mimetype = media::content_type(&filename);
        let preview = self.media.prepare(from, mimetype, small).await?;
        let size = fs::metadata(from).await.map_err(broken)?.len();

        // The small one first: the file exists only once everything of it does.
        let directory = self.files.directory();
        let thumbnail = preview.has_small.then(|| files::thumbnail_name(&filename));
        if let Some(thumbnail) = &thumbnail {
            fs::rename(small, directory.join(thumbnail))
                .await
                .map_err(broken)?;
        }
        fs::rename(from, directory.join(&filename))
            .await
            .map_err(broken)?;

        let attachment = Attachment {
            id,
            message_id: None,
            filename,
            original_name: ticket.name,
            mimetype: mimetype.to_owned(),
            size: i64::try_from(size).unwrap_or(i64::MAX),
            thumbnail_filename: thumbnail,
            width: preview.size.map(|(width, _)| width.into()),
            height: preview.size.map(|(_, height)| height.into()),
            duration: preview.duration,
            playable: preview.is_playable,
            created_at: clock::now(),
        };

        let row = attachment.clone();
        let stored = self
            .store
            .write(move |write| {
                write.execute(
                    "INSERT INTO attachments (id, uploader_id, filename, original_name, mimetype, size, \
                                              thumbnail_filename, width, height, duration, playable, created_at) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                    (
                        row.id,
                        ticket.user_id,
                        row.filename,
                        row.original_name,
                        row.mimetype,
                        row.size,
                        row.thumbnail_filename,
                        row.width,
                        row.height,
                        row.duration,
                        row.playable,
                        row.created_at,
                    ),
                )?;
                Ok::<_, Failure>(())
            })
            .await;
        if let Err(failure) = stored {
            self.files.remove(&attachment.filename);
            if let Some(thumbnail) = &attachment.thumbnail_filename {
                self.files.remove(thumbnail);
            }
            return Err(failure);
        }
        Ok(attachment)
    }
}

/// The ending of a name with its dot, as far as it can be part of one on every
/// system. Everything else about the name is only for reading.
fn ending(name: &str) -> String {
    Path::new(name)
        .extension()
        .and_then(|ending| ending.to_str())
        .filter(|ending| (1..=MAX_ENDING).contains(&ending.len()))
        .filter(|ending| ending.bytes().all(|byte| byte.is_ascii_alphanumeric()))
        .map_or_default(|ending| format!(".{}", ending.to_ascii_lowercase()))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case("photo.JPG", ".jpg")]
    #[case("archive.tar.gz", ".gz")]
    #[case("no ending", "")]
    #[case(".hidden", "")]
    #[case("a.p/ng", "")]
    #[case("a.p ng", "")]
    #[case("a.", "")]
    fn an_ending_is_kept_if_it_is_a_plain_one(#[case] name: &str, #[case] expected: &str) {
        assert_eq!(ending(name), expected);
    }
}
