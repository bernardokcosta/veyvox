//! `/api/admin/storage`: what files take up, and getting rid of those nobody needs.

use axum::{
    Json, Router,
    extract::State,
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use veyvox_protocol::ErrorCode;
use veyvox_services::{
    Refusal,
    storage::{Cleanup, DiskStatus, StorageStats},
};

use super::{Body, Caller, Failed};
use crate::Server;

/// Hours an upload rests before it counts as left behind, if nobody says.
const LEFT_BEHIND: f64 = 1.0;

pub(super) fn routes() -> Router<Server> {
    Router::new()
        .route("/admin/storage/stats", get(stats))
        .route("/admin/storage/orphans", get(orphans))
        .route("/admin/storage/cleanup", post(clean))
        .route("/admin/storage/cleanup-media", post(clean_media))
        .route("/admin/storage/cleanup-tus", post(clean_uploads))
        .route("/admin/storage/disk", get(disk))
        .route("/admin/storage/disk/sweep", post(sweep))
}

async fn stats(State(server): State<Server>, caller: Caller) -> Result<Json<StorageStats>, Failed> {
    server.app.require_admin(caller.id())?;
    Ok(Json(server.app.storage_stats().await?))
}

async fn orphans(State(server): State<Server>, caller: Caller) -> Result<Json<Value>, Failed> {
    server.app.require_admin(caller.id())?;
    let orphans = server.app.orphaned_files().await?;
    Ok(Json(json!({ "orphans": orphans })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Clean {
    #[serde(default)]
    dry_run: bool,
}

async fn clean(
    State(server): State<Server>,
    caller: Caller,
    Body(request): Body<Clean>,
) -> Result<Json<Cleanup>, Failed> {
    server.app.require_admin(caller.id())?;
    Ok(Json(server.app.clean_storage(request.dry_run).await?))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CleanMedia {
    max_age_days: f64,
    #[serde(default)]
    dry_run: bool,
}

async fn clean_media(
    State(server): State<Server>,
    caller: Caller,
    Body(request): Body<CleanMedia>,
) -> Result<Json<Cleanup>, Failed> {
    server.app.require_admin(caller.id())?;
    let days = age(request.max_age_days, "maxAgeDays")?;
    let cleanup = server.app.clean_old_media(days, request.dry_run).await?;
    Ok(Json(cleanup))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CleanUploads {
    max_age_hours: Option<f64>,
    #[serde(default)]
    dry_run: bool,
}

async fn clean_uploads(
    State(server): State<Server>,
    caller: Caller,
    Body(request): Body<CleanUploads>,
) -> Result<Json<Cleanup>, Failed> {
    server.app.require_admin(caller.id())?;
    let hours = age(request.max_age_hours.unwrap_or(LEFT_BEHIND), "maxAgeHours")?;
    let cleanup = server
        .app
        .clean_unfinished_uploads(hours, request.dry_run)
        .await?;
    Ok(Json(cleanup))
}

/// A whole number of days or hours, from 1. Anything else could delete what somebody
/// sent a moment ago.
fn age(value: f64, field: &'static str) -> Result<u32, Refusal> {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "compared with the original right after"
    )]
    let whole = value as u32;
    if whole >= 1 && f64::from(whole).total_cmp(&value).is_eq() {
        Ok(whole)
    } else {
        Err(Refusal::new(ErrorCode::CleanupAgeInvalid).with("field", field))
    }
}

async fn disk(State(server): State<Server>, caller: Caller) -> Result<Json<DiskStatus>, Failed> {
    server.app.require_admin(caller.id())?;
    Ok(Json(server.app.disk_status().await?))
}

/// A disk with enough room is no failure: `run` is `null` then.
async fn sweep(State(server): State<Server>, caller: Caller) -> Result<Json<Value>, Failed> {
    server.app.require_admin(caller.id())?;
    let run = server.app.sweep_disk().await?;
    let status = server.app.disk_status().await?;
    Ok(Json(json!({ "run": run, "status": status })))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case(1.0, Some(1))]
    #[case(3650.0, Some(3650))]
    #[case(0.0, None)]
    #[case(-1.0, None)]
    #[case(1.5, None)]
    #[case(f64::NAN, None)]
    #[case(1e20, None)]
    fn an_age_is_a_whole_number_from_one(#[case] value: f64, #[case] expected: Option<u32>) {
        assert_eq!(age(value, "maxAgeDays").ok(), expected);
    }
}
