//! Keeping a picture somebody sees as a sticker of their own.

use reqwest::{Client, Response, StatusCode, header::CONTENT_TYPE};
use veyvox_domain::stickers::AssetId;
use veyvox_protocol::{ErrorCode, sticker_address, stickers::sticker_asset};

use crate::{
    Origin,
    api::{self, Answer, Api, Failure, NotRead},
};

const MEBIBYTE: u64 = 1024 * 1024;
/// The largest picture that is read from elsewhere, in mebibytes.
pub const MAX_COLLECTED_MB: u64 = 5;
/// The only kind of picture a server has for a sticker.
const STICKER_TYPE: &str = "image/webp";

/// A picture that can become an own sticker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// A sticker of this or another server.
    Sticker {
        /// Its picture.
        id: AssetId,
        /// How it is written in a message.
        token: String,
    },
    /// A file somebody uploaded to this server, by its path.
    Upload(String),
}

impl Source {
    /// What is at an address, or in the text of a message. None for a picture from
    /// anywhere else, which nobody can take from there.
    #[must_use]
    pub fn of(text: &str, server: &Origin) -> Option<Self> {
        if let Some(id) = sticker_asset(text) {
            return Some(Self::Sticker {
                id,
                token: text.to_owned(),
            });
        }
        let path = if text.starts_with('/') {
            text
        } else {
            text.strip_prefix(&server.to_string())?
        };
        let name = path.strip_prefix("/api/uploads/")?;
        let is_whole = !name.is_empty() && !name.contains(['/', '?', '#', '\\']);
        is_whole.then(|| Self::Upload(path.to_owned()))
    }
}

/// Why a picture did not become an own sticker.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum NotCollected {
    /// The server said no, or nothing.
    #[error(transparent)]
    Asked(#[from] Failure),
    /// The picture cannot be had from where it is.
    #[error("the picture cannot be had")]
    Gone,
    /// It is larger than [`MAX_COLLECTED_MB`], or there is nothing in it.
    #[error("the picture is too large")]
    Size,
}

/// Keeps a picture as an own sticker.
///
/// `outside` asks other servers, and has nothing of the account. Only a sticker of another
/// server is read from there, from the address it was drawn from already: the own server
/// never asks for an address a client names.
///
/// # Errors
///
/// See [`NotCollected`].
pub async fn collect(
    api: &Api,
    outside: &Client,
    source: &Source,
    name: &str,
) -> Result<(), NotCollected> {
    let picture = match source {
        Source::Sticker { id, token } => match api.collect_sticker(id, token, name).await {
            Err(failure) if failure.code() == Some(ErrorCode::StickerNotLocal) => {
                let address = sticker_address(token).ok_or(NotCollected::Gone)?;
                let answer = Api::answered(outside.get(address)).await;
                sticker(answer).await?
            }
            answer => return Ok(answer.map(|_| ())?),
        },
        Source::Upload(path) => {
            let answer = Api::answered(outside.get(api.origin().at(path))).await;
            read(answer.map_err(|_| NotCollected::Gone)?).await?
        }
    };
    api.upload_sticker(name, &picture).await?;
    Ok(())
}

/// The picture of a sticker another server answered with, and nothing else.
async fn sticker(answer: Answer<Response>) -> Result<Vec<u8>, NotCollected> {
    let answer = answer.map_err(|_| NotCollected::Gone)?;
    let kind = answer.headers().get(CONTENT_TYPE);
    let is_sticker = kind
        .and_then(|kind| kind.to_str().ok()?.split(';').next())
        .is_some_and(|kind| kind.trim().eq_ignore_ascii_case(STICKER_TYPE));
    if answer.status() != StatusCode::OK || !is_sticker {
        return Err(NotCollected::Gone);
    }
    read(answer).await
}

async fn read(answer: Response) -> Result<Vec<u8>, NotCollected> {
    let picture = api::read(answer, MAX_COLLECTED_MB * MEBIBYTE).await;
    let picture = picture.map_err(|problem| match problem {
        NotRead::BrokenOff => NotCollected::Gone,
        NotRead::TooLarge => NotCollected::Size,
    })?;
    if picture.is_empty() {
        return Err(NotCollected::Size);
    }
    Ok(picture)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn server() -> Origin {
        "https://example.com".parse().unwrap()
    }

    #[test]
    fn a_sticker_of_any_server_can_be_kept() {
        let id = "a".repeat(64);
        let token = format!("sticker:https://example.org/api/stickers/assets/{id}.webp");

        let expected = Source::Sticker {
            id: id.parse().unwrap(),
            token: token.clone(),
        };
        assert_eq!(Source::of(&token, &server()), Some(expected));
    }

    #[rstest]
    #[case("/api/uploads/cat.png")]
    #[case("https://example.com/api/uploads/cat.png")]
    fn a_file_of_the_own_server_can_be_kept(#[case] address: &str) {
        let expected = Source::Upload("/api/uploads/cat.png".to_owned());
        assert_eq!(Source::of(address, &server()), Some(expected));
    }

    #[rstest]
    #[case::elsewhere("https://example.org/api/uploads/cat.png")]
    #[case::looks_like_it("https://example.com.example.org/api/uploads/cat.png")]
    #[case::made_smaller("/api/uploads/cat.png?thumb=1")]
    #[case::deeper("/api/uploads/../users/@me")]
    #[case::nothing("/api/uploads/")]
    #[case::proxied("/api/media/proxy")]
    #[case::text("cat")]
    fn no_other_picture_can_be_kept(#[case] address: &str) {
        assert_eq!(Source::of(address, &server()), None);
    }
}
