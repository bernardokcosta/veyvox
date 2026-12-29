//! Webhooks of a channel, and what programs post through them.

use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, FromRequest, Path, Query, Request, State},
    http::{
        HeaderMap, StatusCode,
        header::{CACHE_CONTROL, CONTENT_TYPE},
    },
    response::{IntoResponse, Response},
    routing::{get, patch, post},
};
use serde::Deserialize;
use serde_json::Value;
use veyvox_domain::ids::{ConversationId, ItemId};
use veyvox_protocol::{
    ErrorCode,
    webhooks::{ChangeWebhook, IssuedWebhook, NewWebhook, Webhook, Webhooks},
};
use veyvox_services::webhooks::{Format, Posted};

use super::{Body, Caller, Done, Failed, Id, Visitor, answer::Ids};
use crate::Server;

/// The largest message a program can post: ten of the longest cards fit several times.
const MAX_POST: usize = 128 * 1024;

pub(super) fn routes() -> Router<Server> {
    let posting = Router::new()
        .route("/webhooks/{id}/{token}", post(post_discord))
        .route("/webhooks/{id}/{token}/slack", post(post_slack))
        .layer(DefaultBodyLimit::max(MAX_POST));

    Router::new()
        .route("/channels/{id}/webhooks", get(list).post(create))
        .route(
            "/channels/{id}/webhooks/{webhook}",
            patch(change).delete(delete),
        )
        .route("/channels/{id}/webhooks/{webhook}/rotate", post(rotate))
        .merge(posting)
}

async fn list(
    State(server): State<Server>,
    caller: Caller,
    Id(channel): Id<ConversationId>,
) -> Result<Json<Webhooks>, Failed> {
    let webhooks = server.app.webhooks(caller.id(), channel).await?;
    Ok(Json(Webhooks { webhooks }))
}

/// An answer with a token in it, which nothing on the way may keep.
struct Issued(IssuedWebhook);

impl IntoResponse for Issued {
    fn into_response(self) -> Response {
        ([(CACHE_CONTROL, "no-store")], Json(self.0)).into_response()
    }
}

async fn create(
    State(server): State<Server>,
    caller: Caller,
    Id(channel): Id<ConversationId>,
    Body(request): Body<NewWebhook>,
) -> Result<(StatusCode, Issued), Failed> {
    let issued = server
        .app
        .create_webhook(caller.id(), channel, request)
        .await?;
    Ok((StatusCode::CREATED, Issued(issued)))
}

async fn change(
    State(server): State<Server>,
    caller: Caller,
    Ids(channel, id): Ids<ConversationId, ItemId>,
    Body(request): Body<ChangeWebhook>,
) -> Result<Json<Webhook>, Failed> {
    let changed = server
        .app
        .change_webhook(caller.id(), channel, id, request)
        .await?;
    Ok(Json(changed))
}

async fn rotate(
    State(server): State<Server>,
    caller: Caller,
    Ids(channel, id): Ids<ConversationId, ItemId>,
) -> Result<Issued, Failed> {
    let issued = server.app.rotate_webhook(caller.id(), channel, id).await?;
    Ok(Issued(issued))
}

async fn delete(
    State(server): State<Server>,
    caller: Caller,
    Ids(channel, id): Ids<ConversationId, ItemId>,
) -> Result<Done, Failed> {
    server.app.delete_webhook(caller.id(), channel, id).await?;
    Ok(Done)
}

#[derive(Default, Deserialize)]
struct Wait {
    /// Whether the program wants to see the message.
    wait: Option<String>,
}

async fn post_discord(
    State(server): State<Server>,
    Visitor(client): Visitor,
    Path((id, token)): Path<(String, String)>,
    Query(query): Query<Wait>,
    request: Request,
) -> Result<Response, Failed> {
    server.limits.webhook(client)?;
    let body = read(request, false).await?;
    let posted = deliver(&server, &id, token, Format::Discord, &body).await?;

    if query.wait.as_deref() == Some("true") {
        Ok(Json(posted.as_discord()).into_response())
    } else {
        Ok(StatusCode::NO_CONTENT.into_response())
    }
}

async fn post_slack(
    State(server): State<Server>,
    Visitor(client): Visitor,
    Path((id, token)): Path<(String, String)>,
    request: Request,
) -> Result<&'static str, Failed> {
    server.limits.webhook(client)?;
    let body = read(request, true).await?;
    deliver(&server, &id, token, Format::Slack, &body).await?;
    Ok("ok")
}

async fn deliver(
    server: &Server,
    id: &str,
    token: String,
    format: Format,
    body: &Value,
) -> Result<Posted, Failed> {
    let id = id.parse().map_err(|_| ErrorCode::NotFound)?;
    let posted = server
        .app
        .post_through_webhook(id, token, format, body)
        .await?;
    Ok(posted)
}

/// The body of a program. One that is no JSON is `null`, which no format takes, so that
/// it is refused after the token and not before. Older programs for Slack send a form
/// with the JSON in it.
async fn read(request: Request, can_be_form: bool) -> Result<Value, Failed> {
    let kind = kind_of(request.headers());
    let is_form = can_be_form && kind == "application/x-www-form-urlencoded";
    if kind != "application/json" && !is_form {
        return Err(Failed::with_status(
            ErrorCode::InvalidBody,
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
        ));
    }

    let bytes = Bytes::from_request(request, &())
        .await
        .map_err(|rejection| Failed::with_status(ErrorCode::InvalidBody, rejection.status()))?;
    let json = if is_form {
        let payload = url::form_urlencoded::parse(&bytes).find(|(name, _)| name == "payload");
        payload.and_then(|(_, payload)| serde_json::from_str(&payload).ok())
    } else {
        serde_json::from_slice(&bytes).ok()
    };
    Ok(json.unwrap_or_default())
}

/// What a body is, without how it is written.
fn kind_of(headers: &HeaderMap) -> String {
    headers
        .get(CONTENT_TYPE)
        .and_then(|kind| kind.to_str().ok())
        .and_then(|kind| kind.split(';').next())
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
}
