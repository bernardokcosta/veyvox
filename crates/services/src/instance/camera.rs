//! What admins decide about cameras.

use serde_json::Value;
use veyvox_protocol::{
    ErrorCode,
    admin::{CameraLimits, CameraMode, ChangeCamera, FRAMERATES, RESOLUTIONS},
};
use veyvox_store::rusqlite::{self, Row};

use super::numbers::{chosen, join, out_of_range, split, whole};
use crate::Refusal;

/// Bounds of the bounds.
const BITRATES: std::ops::RangeInclusive<i64> = 100..=1_000_000;

const MODES: [CameraMode; 2] = [CameraMode::Fixed, CameraMode::UserChoice];

/// How a mode is stored.
const fn name(mode: CameraMode) -> &'static str {
    match mode {
        CameraMode::Fixed => "fixed",
        CameraMode::UserChoice => "user-choice",
    }
}

fn mode_of(text: &str) -> Option<CameraMode> {
    MODES.into_iter().find(|mode| name(*mode) == text)
}

/// The columns [`read`] reads by name.
pub(super) const COLUMNS: &str = "camera_mode, camera_default_resolution, camera_default_framerate, \
    camera_default_bitrate_kbps, camera_allowed_resolutions, camera_allowed_framerates, \
    camera_min_bitrate_kbps, camera_max_bitrate_kbps, camera_allow_custom_bitrate";

pub(super) fn read(row: &Row<'_>) -> rusqlite::Result<CameraLimits> {
    let list = |column, allowed| -> rusqlite::Result<_> {
        Ok(split(&row.get::<_, String>(column)?, allowed))
    };

    Ok(CameraLimits {
        mode: mode_of(&row.get::<_, String>("camera_mode")?).unwrap_or(CameraMode::Fixed),
        default_resolution: row.get("camera_default_resolution")?,
        default_framerate: row.get("camera_default_framerate")?,
        default_bitrate_kbps: row.get("camera_default_bitrate_kbps")?,
        allowed_resolutions: list("camera_allowed_resolutions", RESOLUTIONS)?,
        allowed_framerates: list("camera_allowed_framerates", FRAMERATES)?,
        min_bitrate_kbps: row.get("camera_min_bitrate_kbps")?,
        max_bitrate_kbps: row.get("camera_max_bitrate_kbps")?,
        allow_custom_bitrate: row.get("camera_allow_custom_bitrate")?,
    })
}

pub(super) fn save(
    limits: &CameraLimits,
    connection: &rusqlite::Connection,
) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE instance_settings SET camera_mode = ?1, camera_default_resolution = ?2, \
         camera_default_framerate = ?3, camera_default_bitrate_kbps = ?4, camera_allowed_resolutions = ?5, \
         camera_allowed_framerates = ?6, camera_min_bitrate_kbps = ?7, camera_max_bitrate_kbps = ?8, \
         camera_allow_custom_bitrate = ?9",
        rusqlite::params![
            name(limits.mode),
            limits.default_resolution,
            limits.default_framerate,
            limits.default_bitrate_kbps,
            join(&limits.allowed_resolutions, ","),
            join(&limits.allowed_framerates, ","),
            limits.min_bitrate_kbps,
            limits.max_bitrate_kbps,
            limits.allow_custom_bitrate,
        ],
    )?;
    Ok(())
}

/// The limits after a change, if they still make sense together.
pub(super) fn changed(old: CameraLimits, change: ChangeCamera) -> Result<CameraLimits, Refusal> {
    let bitrate = |change, before, range| match change {
        Some(value) => whole(value, range, ErrorCode::CameraBitrateOutOfRange),
        None => Ok(before),
    };

    let mode = match change.mode {
        Some(mode) => mode_of(&mode).ok_or(Refusal::new(ErrorCode::CameraModeInvalid))?,
        None => old.mode,
    };
    let allowed_resolutions = changed_list(
        change.allowed_resolutions,
        old.allowed_resolutions,
        RESOLUTIONS,
        ErrorCode::CameraResolutionsInvalid,
    )?;
    let allowed_framerates = changed_list(
        change.allowed_framerates,
        old.allowed_framerates,
        FRAMERATES,
        ErrorCode::CameraFrameratesInvalid,
    )?;

    let min_bitrate_kbps = bitrate(change.min_bitrate_kbps, old.min_bitrate_kbps, BITRATES)?;
    let max_bitrate_kbps = bitrate(change.max_bitrate_kbps, old.max_bitrate_kbps, BITRATES)?;
    if min_bitrate_kbps >= max_bitrate_kbps {
        return Err(out_of_range(&BITRATES, ErrorCode::CameraBitrateOutOfRange));
    }
    let default_bitrate_kbps = bitrate(
        change.default_bitrate_kbps,
        old.default_bitrate_kbps,
        min_bitrate_kbps..=max_bitrate_kbps,
    )?;
    let default_range = min_bitrate_kbps..=max_bitrate_kbps;
    if !default_range.contains(&default_bitrate_kbps) {
        return Err(out_of_range(
            &default_range,
            ErrorCode::CameraBitrateOutOfRange,
        ));
    }

    let default_resolution = change.default_resolution.unwrap_or(old.default_resolution);
    let default_framerate = change.default_framerate.unwrap_or(old.default_framerate);
    for (value, allowed, field) in [
        (default_resolution, &allowed_resolutions, "resolution"),
        (default_framerate, &allowed_framerates, "framerate"),
    ] {
        if !allowed.contains(&value) {
            return Err(Refusal::new(ErrorCode::CameraDefaultNotAllowed).with("field", field));
        }
    }

    Ok(CameraLimits {
        mode,
        default_resolution,
        default_framerate,
        default_bitrate_kbps,
        allowed_resolutions,
        allowed_framerates,
        min_bitrate_kbps,
        max_bitrate_kbps,
        allow_custom_bitrate: change
            .allow_custom_bitrate
            .unwrap_or(old.allow_custom_bitrate),
    })
}

/// Another list of allowed values, which cannot be empty.
fn changed_list(
    change: Option<Vec<Value>>,
    old: Vec<i64>,
    allowed: &[i64],
    code: ErrorCode,
) -> Result<Vec<i64>, Refusal> {
    let refused = |invalid: String| {
        Refusal::new(code)
            .with("invalid", invalid)
            .with("allowed", join(allowed, ", "))
    };

    match change {
        Some(sent) if sent.is_empty() => Err(refused(String::new())),
        Some(sent) => chosen(&sent, allowed).map_err(refused),
        None if old.is_empty() => Err(refused(String::new())),
        None => Ok(old),
    }
}
