//! From what somebody sends to a picture that is a sticker.

use base64::{Engine as _, prelude::BASE64_STANDARD};
use image::ImageFormat;
use serde::Deserialize;
use std::path::PathBuf;
use veyvox_domain::ids::UserId;
use veyvox_protocol::ErrorCode;

use super::names;
use crate::{
    App, AssetId, Failure, Refusal, Result,
    images::{self, Fit, Unfit},
    uploads,
};

/// As large as a sticker is ever shown, for sharp screens.
const STICKER: Fit = Fit {
    formats: &[
        ImageFormat::Png,
        ImageFormat::Jpeg,
        ImageFormat::WebP,
        ImageFormat::Gif,
    ],
    side: 512,
    quality: 80,
    may_move: true,
    max_pixels: 64 * 1024 * 1024,
};
/// In the list to choose from.
const PREVIEW: Fit = Fit {
    side: 128,
    quality: 65,
    ..STICKER
};

/// A sticker on its way here.
#[derive(Clone, Deserialize)]
pub struct StickerUpload {
    /// What it is called.
    pub name: String,
    /// Its picture in base64.
    pub image: String,
}

struct Drawn {
    picture: Vec<u8>,
    preview: Option<Vec<u8>>,
}

impl App {
    /// The largest picture of a sticker, in bytes: what admins decided, or the
    /// operator.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be read.
    pub async fn max_sticker_size(&self) -> Result<u64> {
        let decided: Option<i64> = self
            .store
            .read(|connection| {
                connection
                    .query_row(
                        "SELECT max_sticker_size_bytes FROM instance_settings",
                        [],
                        |row| row.get(0),
                    )
                    .map_err(Failure::from)
            })
            .await?;

        Ok(decided
            .and_then(|size| u64::try_from(size).ok())
            .unwrap_or(self.settings.max_sticker_size))
    }

    /// Whether somebody may upload one more, and what it would be called.
    pub(super) fn admit_sticker(&self, user_id: UserId, name: &str) -> Result<String> {
        let name = names::check(name)?;
        self.sticker_uploads.take(user_id)?;
        Ok(name)
    }

    /// Draws a picture somebody sent as a sticker and keeps it.
    ///
    /// # Errors
    ///
    /// Refuses what is no base64 with `validation_failed`, what is too large with
    /// `file_too_large` or `sticker_pixel_limit_exceeded`, and what is no picture with
    /// `sticker_invalid_image`.
    pub(super) async fn draw_sticker(&self, image: String) -> Result<AssetId> {
        let most = self.max_sticker_size().await?;
        let drawn = self.media.work(move || draw(&image, most)).await??;
        self.keep_asset(&self.stickers, drawn.picture, drawn.preview)
            .await
    }

    /// Where the picture of a sticker is, or its small one. Those from before there
    /// were small ones get theirs the first time.
    ///
    /// # Errors
    ///
    /// Refuses with `sticker_not_found`.
    pub async fn sticker_file(&self, id: AssetId, is_preview: bool) -> Result<PathBuf> {
        if !self.has_asset(&self.stickers, &id).await? {
            return Err(ErrorCode::StickerNotFound.into());
        }
        let path = self.stickers.path(&id);
        if !is_preview {
            return Ok(path);
        }

        let preview = self.stickers.preview_path(&id);
        if tokio::fs::try_exists(&preview).await.unwrap_or(false) {
            return Ok(preview);
        }
        let from = path.clone();
        let drawn = self
            .media
            .work(move || Some(images::fitted(&std::fs::read(from).ok()?, PREVIEW)))
            .await?;
        let Some(Ok(drawn)) = drawn else {
            return Ok(path);
        };
        match self.stickers.write(&preview, &drawn).await {
            Ok(()) => Ok(preview),
            Err(error) => {
                tracing::warn!(%error, "a sticker has no small picture");
                Ok(path)
            }
        }
    }
}

fn draw(image: &str, most: u64) -> Result<Drawn> {
    let is_within = |bytes: &[u8]| u64::try_from(bytes.len()).is_ok_and(|size| size <= most);
    let invalid =
        || Refusal::new(ErrorCode::StickerInvalidImage).with("max", uploads::megabytes(most));

    let source = BASE64_STANDARD
        .decode(image)
        .ok()
        .filter(|source| !source.is_empty())
        .ok_or(ErrorCode::ValidationFailed)?;
    if !is_within(&source) {
        return Err(uploads::too_large(most).into());
    }

    let picture = match images::fitted(&source, STICKER) {
        Ok(picture) if is_within(&picture) => picture,
        Err(Unfit::TooManyPixels) => return Err(ErrorCode::StickerPixelLimitExceeded.into()),
        Ok(_) | Err(Unfit::Unreadable(_)) => return Err(invalid().into()),
    };
    Ok(Drawn {
        picture,
        preview: images::fitted(&source, PREVIEW).ok(),
    })
}
