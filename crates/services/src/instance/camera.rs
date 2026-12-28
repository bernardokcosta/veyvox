//! What admins decide about cameras.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use veyvox_protocol::ErrorCode;
use veyvox_store::rusqlite::{self, Row};

use super::{
    FRAMERATES, RESOLUTIONS,
    numbers::{chosen, join, out_of_range, split, whole},
};
use crate::Refusal;

/// Bounds of the bounds.
const BITRATES: std::ops::RangeInclusive<i64> = 100..=1_000_000;

/// Whether people choose how their camera looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CameraMode {
    /// Everybody's camera is as the admins decided.
    Fixed,
    /// Everybody chooses, within the limits.
    UserChoice,
}

impl CameraMode {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Fixed => "fixed",
            Self::UserChoice => "user-choice",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        [Self::Fixed, Self::UserChoice]
            .into_iter()
            .find(|mode| mode.as_str() == text)
    }
}

/// The limits of cameras.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct CameraLimits {
    pub mode: CameraMode,
    pub default_resolution: i64,
    pub default_framerate: i64,
    pub default_bitrate_kbps: i64,
    pub allowed_resolutions: Vec<i64>,
    pub allowed_framerates: Vec<i64>,
    pub min_bitrate_kbps: i64,
    pub max_bitrate_kbps: i64,
    pub allow_custom_bitrate: bool,
}

/// A change of them. What is left out stays.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct ChangeCamera {
    pub mode: Option<String>,
    pub default_resolution: Option<i64>,
    pub default_framerate: Option<i64>,
    pub default_bitrate_kbps: Option<f64>,
    pub allowed_resolutions: Option<Vec<Value>>,
    pub allowed_framerates: Option<Vec<Value>>,
    pub min_bitrate_kbps: Option<f64>,
    pub max_bitrate_kbps: Option<f64>,
    pub allow_custom_bitrate: Option<bool>,
}

impl CameraLimits {
    /// The columns [`CameraLimits::read`] reads by name.
    pub(super) const COLUMNS: &'static str = "camera_mode, camera_default_resolution, camera_default_framerate, \
        camera_default_bitrate_kbps, camera_allowed_resolutions, camera_allowed_framerates, \
        camera_min_bitrate_kbps, camera_max_bitrate_kbps, camera_allow_custom_bitrate";

    pub(super) fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        let list = |column, allowed| -> rusqlite::Result<_> {
            Ok(split(&row.get::<_, String>(column)?, allowed))
        };

        Ok(Self {
            mode: CameraMode::parse(&row.get::<_, String>("camera_mode")?)
                .unwrap_or(CameraMode::Fixed),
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

    pub(super) fn save(&self, connection: &rusqlite::Connection) -> rusqlite::Result<()> {
        connection.execute(
            "UPDATE instance_settings SET camera_mode = ?1, camera_default_resolution = ?2, \
             camera_default_framerate = ?3, camera_default_bitrate_kbps = ?4, camera_allowed_resolutions = ?5, \
             camera_allowed_framerates = ?6, camera_min_bitrate_kbps = ?7, camera_max_bitrate_kbps = ?8, \
             camera_allow_custom_bitrate = ?9",
            rusqlite::params![
                self.mode.as_str(),
                self.default_resolution,
                self.default_framerate,
                self.default_bitrate_kbps,
                join(&self.allowed_resolutions, ","),
                join(&self.allowed_framerates, ","),
                self.min_bitrate_kbps,
                self.max_bitrate_kbps,
                self.allow_custom_bitrate,
            ],
        )?;
        Ok(())
    }

    /// The limits after a change, if they still make sense together.
    pub(super) fn changed(self, change: ChangeCamera) -> Result<Self, Refusal> {
        let bitrate = |change, old, range| match change {
            Some(value) => whole(value, range, ErrorCode::CameraBitrateOutOfRange),
            None => Ok(old),
        };

        let mode = match change.mode {
            Some(mode) => {
                CameraMode::parse(&mode).ok_or(Refusal::new(ErrorCode::CameraModeInvalid))?
            }
            None => self.mode,
        };
        let allowed_resolutions = changed_list(
            change.allowed_resolutions,
            self.allowed_resolutions,
            RESOLUTIONS,
            ErrorCode::CameraResolutionsInvalid,
        )?;
        let allowed_framerates = changed_list(
            change.allowed_framerates,
            self.allowed_framerates,
            FRAMERATES,
            ErrorCode::CameraFrameratesInvalid,
        )?;

        let min_bitrate_kbps = bitrate(change.min_bitrate_kbps, self.min_bitrate_kbps, BITRATES)?;
        let max_bitrate_kbps = bitrate(change.max_bitrate_kbps, self.max_bitrate_kbps, BITRATES)?;
        if min_bitrate_kbps >= max_bitrate_kbps {
            return Err(out_of_range(&BITRATES, ErrorCode::CameraBitrateOutOfRange));
        }
        let default_bitrate_kbps = bitrate(
            change.default_bitrate_kbps,
            self.default_bitrate_kbps,
            min_bitrate_kbps..=max_bitrate_kbps,
        )?;
        let default_range = min_bitrate_kbps..=max_bitrate_kbps;
        if !default_range.contains(&default_bitrate_kbps) {
            return Err(out_of_range(
                &default_range,
                ErrorCode::CameraBitrateOutOfRange,
            ));
        }

        let default_resolution = change.default_resolution.unwrap_or(self.default_resolution);
        let default_framerate = change.default_framerate.unwrap_or(self.default_framerate);
        for (value, allowed, field) in [
            (default_resolution, &allowed_resolutions, "resolution"),
            (default_framerate, &allowed_framerates, "framerate"),
        ] {
            if !allowed.contains(&value) {
                return Err(Refusal::new(ErrorCode::CameraDefaultNotAllowed).with("field", field));
            }
        }

        Ok(Self {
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
                .unwrap_or(self.allow_custom_bitrate),
        })
    }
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
