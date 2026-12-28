//! Who a request is from.

use axum::{
    extract::FromRequestParts,
    http::{Method, header::AUTHORIZATION, request::Parts},
};
use veyvox_domain::ids::UserId;
use veyvox_protocol::ErrorCode;
use veyvox_services::accounts::tokens::Actor;

use super::{Failed, client_address::Client};
use crate::Server;

/// Somebody who is signed in.
pub struct Caller(pub Actor);

impl Caller {
    /// Which account.
    pub const fn id(&self) -> UserId {
        self.0.user_id
    }
}

impl FromRequestParts<Server> for Caller {
    type Rejection = Failed;

    async fn from_request_parts(parts: &mut Parts, server: &Server) -> Result<Self, Failed> {
        let actor = signed_in(parts, server).await?;

        let reads = parts.method == Method::GET || parts.method == Method::HEAD;
        server.limits.account(actor.user_id, reads)?;
        Ok(Self(actor))
    }
}

/// Who sent these headers. For what has limits of its own; everything else asks for a
/// [`Caller`].
pub(super) async fn signed_in(parts: &Parts, server: &Server) -> Result<Actor, Failed> {
    let token = parts
        .headers
        .get(AUTHORIZATION)
        .and_then(|header| header.to_str().ok())
        .and_then(|header| {
            header
                .strip_prefix("Bearer ")
                .or_else(|| header.strip_prefix("Bot "))
        })
        .ok_or(ErrorCode::Unauthorized)?;
    Ok(server.app.authenticate(token).await?)
}

/// Anybody, and which account if they say so. For what is public but looks different
/// for some.
pub struct Guest(pub Option<UserId>);

impl FromRequestParts<Server> for Guest {
    type Rejection = Failed;

    async fn from_request_parts(parts: &mut Parts, server: &Server) -> Result<Self, Failed> {
        if let Ok(caller) = Caller::from_request_parts(parts, server).await {
            return Ok(Self(Some(caller.id())));
        }
        Visitor::from_request_parts(parts, server).await?;
        Ok(Self(None))
    }
}

/// Anybody. Limited by where they are.
pub struct Visitor(pub Client);

#[expect(clippy::unused_async_trait_impl, reason = "the trait is asynchronous")]
impl FromRequestParts<Server> for Visitor {
    type Rejection = Failed;

    async fn from_request_parts(parts: &mut Parts, server: &Server) -> Result<Self, Failed> {
        let client = parts
            .extensions
            .get::<Client>()
            .copied()
            .ok_or(ErrorCode::InternalError)?;
        server.limits.visitor(client)?;
        Ok(Self(client))
    }
}
