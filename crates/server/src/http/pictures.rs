//! Pictures and sounds that come inside JSON, which is larger than all other JSON.

use std::time::Duration;

use axum::{
    body::{Body, BodyDataStream},
    extract::FromRequestParts as _,
    http::request::Parts,
};
use futures_util::StreamExt as _;
use serde::de::DeserializeOwned;
use tokio::time::timeout;
use veyvox_domain::ids::UserId;
use veyvox_protocol::ErrorCode;
use veyvox_services::Refusal;

use super::{Caller, Failed};
use crate::Server;

/// Room for what is around the file.
const AROUND: u64 = 4096;
/// The largest body, whatever admins decided: it is in memory as a whole.
const MAX_BODY: u64 = 500 * 1024 * 1024;
/// How much of a body that is too large is still read, and for how long.
const MAX_DISCARDED: usize = 16 * 1024 * 1024;
const DISCARDING: Duration = Duration::from_secs(10);
const MEBIBYTE: u64 = 1024 * 1024;

/// Who sends this. Nothing of the body is read for anybody else.
pub(super) async fn sender(parts: &mut Parts, server: &Server) -> Result<UserId, Failed> {
    Ok(Caller::from_request_parts(parts, server).await?.id())
}

/// Reads JSON with a file of up to `most` bytes in base64 in it.
pub(super) async fn read<T: DeserializeOwned>(body: Body, most: u64) -> Result<T, Failed> {
    // Four characters for three bytes.
    let budget = (most.div_ceil(3).saturating_mul(4).saturating_add(AROUND)).min(MAX_BODY);
    let budget = usize::try_from(budget).unwrap_or(usize::MAX);

    let mut parts = body.into_data_stream();
    let mut content = Vec::new();
    while let Some(part) = parts.next().await {
        let part = part.map_err(|error| {
            tracing::debug!(%error, "a file in JSON breaks off");
            ErrorCode::ValidationFailed
        })?;
        if content.len() + part.len() > budget {
            let _ = timeout(DISCARDING, discard(parts)).await;
            return Err(Refusal::new(ErrorCode::FileTooLarge)
                .with("max", (most / MEBIBYTE).max(1))
                .into());
        }
        content.extend_from_slice(&part);
    }
    serde_json::from_slice(&content).map_err(|_| ErrorCode::ValidationFailed.into())
}

/// Reads on for a while: somebody who is still sending does not hear the answer.
async fn discard(mut parts: BodyDataStream) {
    let mut discarded = 0;
    while let Some(Ok(part)) = parts.next().await {
        discarded += part.len();
        if discarded > MAX_DISCARDED {
            return;
        }
    }
}
