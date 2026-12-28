//! Icons of the games people play. The desktop client finds them on somebody's own
//! machine and brings them here, so that others see them without asking anybody else.

use std::path::PathBuf;

use base64::{Engine as _, prelude::BASE64_STANDARD};
use image::ImageFormat;
use serde::Serialize;
use veyvox_domain::ids::UserId;
use veyvox_protocol::ErrorCode;

use crate::{
    App, AssetId, Failure, Refusal, Result, clock,
    images::{self, Fit},
};

/// The largest picture somebody can send, in bytes.
pub const MAX_GAME_ICON: u64 = 512 * 1024;
/// The same as people are told, in megabytes.
const MAX_MEGABYTES: f64 = 0.5;
/// As many as one account can bring.
const MAX_PER_ACCOUNT: i64 = 25_600;
const ICON: Fit = Fit {
    formats: &[ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::WebP],
    side: 256,
    quality: 80,
    may_move: false,
    max_pixels: 16 * 1024 * 1024,
};

/// An icon that is here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GameIcon {
    id: AssetId,
    url: String,
}

impl App {
    /// Keeps the icon of a game. One that is here already stays for longer.
    ///
    /// # Errors
    ///
    /// Refuses too many at once with `rate_limited`, what is no base64 with
    /// `validation_failed`, what is no picture or too large with
    /// `game_icon_invalid_image`, and more than somebody can bring with
    /// `game_icon_collection_full`.
    pub async fn upload_game_icon(&self, user_id: UserId, image: String) -> Result<GameIcon> {
        self.icon_uploads.take(user_id)?;
        let icon = self.media.work(move || draw(&image)).await??;
        let id = self.keep_asset(&self.game_icons, icon, None).await?;

        let claimed = id.clone();
        self.store
            .write(move |write| {
                let renewed = write.execute(
                    "UPDATE game_icons SET created_at = ?3 WHERE user_id = ?1 AND icon_id = ?2",
                    (user_id, &claimed, clock::now()),
                )?;
                if renewed > 0 {
                    return Ok(());
                }

                let count: i64 = write.query_row(
                    "SELECT count(*) FROM game_icons WHERE user_id = ?1",
                    [user_id],
                    |row| row.get(0),
                )?;
                if count >= MAX_PER_ACCOUNT {
                    return Err(Refusal::new(ErrorCode::GameIconCollectionFull)
                        .with("max", MAX_PER_ACCOUNT)
                        .into());
                }
                write.execute(
                    "INSERT INTO game_icons (user_id, icon_id, created_at) VALUES (?1, ?2, ?3)",
                    (user_id, &claimed, clock::now()),
                )?;
                Ok::<_, Failure>(())
            })
            .await?;

        Ok(GameIcon {
            url: format!(
                "{}/api/game-icons/assets/{}.webp",
                self.settings.public_origin,
                id.as_str()
            ),
            id,
        })
    }

    /// Where an icon is.
    ///
    /// # Errors
    ///
    /// Refuses with `game_icon_not_found`.
    pub async fn game_icon_file(&self, id: AssetId) -> Result<PathBuf> {
        if self.has_asset(&self.game_icons, &id).await? {
            Ok(self.game_icons.path(&id))
        } else {
            Err(ErrorCode::GameIconNotFound.into())
        }
    }
}

fn draw(image: &str) -> Result<Vec<u8>> {
    let is_within =
        |bytes: &[u8]| u64::try_from(bytes.len()).is_ok_and(|size| size <= MAX_GAME_ICON);
    let source = BASE64_STANDARD
        .decode(image)
        .ok()
        .filter(|source| !source.is_empty())
        .ok_or(ErrorCode::ValidationFailed)?;

    Some(source)
        .filter(|source| is_within(source))
        .and_then(|source| images::fitted(&source, ICON).ok())
        .ok_or_else(|| {
            Refusal::new(ErrorCode::GameIconInvalidImage)
                .with("max", MAX_MEGABYTES)
                .into()
        })
}
