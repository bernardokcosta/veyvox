//! Reading requests and writing refusals.

use axum::{
    Json,
    extract::{FromRequest, FromRequestParts, Path, Request},
    http::{
        HeaderValue, StatusCode,
        header::{CONTENT_TYPE, RETRY_AFTER},
        request::Parts,
    },
    response::{IntoResponse, Response},
};
use serde::de::DeserializeOwned;
use veyvox_domain::ids::{CategoryId, ConversationId, ItemId, MessageId, RoleId, SpaceId, UserId};
use veyvox_protocol::{ErrorBody, ErrorCode};
use veyvox_services::{
    AssetId, Failure, Refusal,
    stickers::{PackId, PackItemId},
};

/// A refusal, or a breakdown, as an answer.
#[derive(Debug)]
pub struct Failed(ErrorBody);

impl Failed {
    /// A refusal with another status than its code has, where that is what tells
    /// programs what is wrong.
    pub(super) fn with_status(code: ErrorCode, status: StatusCode) -> Self {
        let mut body: ErrorBody = Refusal::new(code).into();
        body.status_code = status.as_u16();
        Self(body)
    }
}

impl<T: Into<Failure>> From<T> for Failed {
    fn from(failure: T) -> Self {
        Self(failure.into().into())
    }
}

impl IntoResponse for Failed {
    fn into_response(self) -> Response {
        let status =
            StatusCode::from_u16(self.0.status_code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let retry_after = self.0.retry_after;

        let mut response = (status, Json(self.0)).into_response();
        if let Some(seconds) = retry_after {
            response
                .headers_mut()
                .insert(RETRY_AFTER, HeaderValue::from(seconds));
        }
        response
    }
}

/// The answer to something that has nothing to say: `{"success":true}`.
pub struct Done;

impl IntoResponse for Done {
    fn into_response(self) -> Response {
        Json(serde_json::json!({ "success": true })).into_response()
    }
}

/// A JSON body.
pub struct Body<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned> FromRequest<S> for Body<T> {
    type Rejection = Failed;

    async fn from_request(request: Request, state: &S) -> Result<Self, Failed> {
        Json::from_request(request, state)
            .await
            .map(|Json(body)| Self(body))
            .map_err(|rejection| {
                tracing::debug!(%rejection, "a body cannot be read");
                Refusal::new(ErrorCode::ValidationFailed).into()
            })
    }
}

/// A JSON body that can be left out.
pub struct MaybeBody<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned + Default> FromRequest<S> for MaybeBody<T> {
    type Rejection = Failed;

    async fn from_request(request: Request, state: &S) -> Result<Self, Failed> {
        if !request.headers().contains_key(CONTENT_TYPE) {
            return Ok(Self(T::default()));
        }
        Body::from_request(request, state)
            .await
            .map(|Body(body)| Self(body))
    }
}

/// An id in the path. One that is no number names nothing.
pub struct Id<T>(pub T);

/// What an id is of.
pub trait Named: std::str::FromStr + Send {
    /// The answer if there is no such thing.
    const NOT_FOUND: ErrorCode;
}

impl<S: Send + Sync, T: Named> FromRequestParts<S> for Id<T> {
    type Rejection = Failed;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Failed> {
        let Path(id) = Path::<String>::from_request_parts(parts, state)
            .await
            .map_err(|_| T::NOT_FOUND)?;
        Ok(id.parse().map(Self).map_err(|_| T::NOT_FOUND)?)
    }
}

/// Two ids in the path.
pub struct Ids<A, B>(pub A, pub B);

impl<S: Send + Sync, A: Named, B: Named> FromRequestParts<S> for Ids<A, B> {
    type Rejection = Failed;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Failed> {
        let Path((a, b)) = Path::<(String, String)>::from_request_parts(parts, state)
            .await
            .map_err(|_| A::NOT_FOUND)?;
        Ok(Self(
            a.parse().map_err(|_| A::NOT_FOUND)?,
            b.parse().map_err(|_| B::NOT_FOUND)?,
        ))
    }
}

macro_rules! named {
    ($($id:ty => $code:ident,)+) => {
        $(impl Named for $id { const NOT_FOUND: ErrorCode = ErrorCode::$code; })+
    };
}

named! {
    UserId => UserNotFound,
    SpaceId => SpaceNotFound,
    RoleId => NotFound,
    CategoryId => CategoryNotFound,
    ConversationId => ChannelNotFound,
    MessageId => MessageNotFound,
    ItemId => NotFound,
    AssetId => StickerNotFound,
    PackId => StickerPackNotFound,
    PackItemId => StickerNotFound,
}
