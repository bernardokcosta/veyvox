//! What admins decide about shared screens and cameras. Clients keep to it when they
//! send a picture.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Number, Value};
use veyvox_domain::ids::UserId;
use veyvox_protocol::{ErrorCode, Patch};
use veyvox_store::{
    StoreError,
    rusqlite::{self, Connection, Row, params},
};

use super::{
    CameraLimits, ChangeCamera, FRAMERATES, RESOLUTIONS,
    numbers::{chosen, join, split, whole},
};
use crate::{App, Failure, Refusal, Result, clock};

const MAX_BITRATE: i64 = 1_000_000;
const NATIVE: &str = "native";

/// How large a shared screen may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Resolution {
    /// So many lines.
    Lines(i64),
    /// As large as it is, on the wire `native`.
    #[serde(serialize_with = "write_native")]
    Native,
}

fn write_native<S: serde::Serializer>(serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(NATIVE)
}

/// `GET /settings/streaming`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct StreamingLimits {
    pub max_bitrate_kbps: i64,
    pub min_bitrate_kbps: i64,
    pub bitrate_step_kbps: i64,
    /// `Native` is the last of them.
    pub allowed_resolutions: Vec<Resolution>,
    pub allowed_framerates: Vec<i64>,
    pub max_resolution: i64,
    pub max_framerate: i64,
    /// Bitrates that are not the usual ones, by `lines_framerate`.
    pub bitrate_matrix_overrides: Option<BTreeMap<String, Number>>,
    pub allow_custom_bitrate: bool,
    pub camera: CameraLimits,
}

/// `PATCH /settings/streaming`. What is left out stays.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct ChangeStreaming {
    pub max_bitrate_kbps: Option<f64>,
    pub min_bitrate_kbps: Option<f64>,
    pub bitrate_step_kbps: Option<f64>,
    pub allowed_resolutions: Option<Vec<Value>>,
    pub allowed_framerates: Option<Vec<Value>>,
    pub max_resolution: Option<f64>,
    pub max_framerate: Option<f64>,
    pub bitrate_matrix_overrides: Patch<Value>,
    pub allow_custom_bitrate: Option<bool>,
    pub camera: Option<ChangeCamera>,
}

impl App {
    /// The limits, for everybody who is signed in.
    ///
    /// # Errors
    ///
    /// Fails if they cannot be read.
    pub async fn streaming_limits(&self) -> Result<StreamingLimits> {
        Ok(self.store.read(StreamingLimits::load).await?)
    }

    /// Changes them.
    ///
    /// # Errors
    ///
    /// Refuses with `forbidden`, or with what is wrong with a value.
    pub async fn change_streaming(
        &self,
        user_id: UserId,
        change: ChangeStreaming,
    ) -> Result<StreamingLimits> {
        self.require_admin(user_id)?;
        self.store
            .write(move |write| {
                let limits = StreamingLimits::load(write)?.changed(change)?;
                limits.save(write)?;
                Ok::<_, Failure>(limits)
            })
            .await
    }
}

impl StreamingLimits {
    fn load(connection: &Connection) -> Result<Self, StoreError> {
        let limits = connection.query_row(
            &format!(
                "SELECT max_bitrate_kbps, min_bitrate_kbps, bitrate_step_kbps, allowed_resolutions, \
                 allowed_framerates, max_resolution, max_framerate, bitrate_matrix_overrides, \
                 allow_custom_bitrate, {} FROM instance_settings",
                CameraLimits::COLUMNS
            ),
            [],
            Self::read,
        )?;
        Ok(limits)
    }

    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        let resolutions: String = row.get("allowed_resolutions")?;
        let has_native = resolutions.split(',').any(|text| text.trim() == NATIVE);
        let framerates: String = row.get("allowed_framerates")?;
        let overrides: Option<String> = row.get("bitrate_matrix_overrides")?;

        Ok(Self {
            max_bitrate_kbps: row.get("max_bitrate_kbps")?,
            min_bitrate_kbps: row.get("min_bitrate_kbps")?,
            bitrate_step_kbps: row.get("bitrate_step_kbps")?,
            allowed_resolutions: resolutions_of(split(&resolutions, RESOLUTIONS), has_native),
            allowed_framerates: split(&framerates, FRAMERATES),
            max_resolution: row.get("max_resolution")?,
            max_framerate: row.get("max_framerate")?,
            bitrate_matrix_overrides: overrides
                .and_then(|text| serde_json::from_str(&text).ok())
                .filter(|overrides: &BTreeMap<_, _>| !overrides.is_empty()),
            allow_custom_bitrate: row.get("allow_custom_bitrate")?,
            camera: CameraLimits::read(row)?,
        })
    }

    fn save(&self, connection: &Connection) -> Result<()> {
        let resolutions: Vec<_> = self.allowed_resolutions.iter().map(name).collect();
        let overrides = self
            .bitrate_matrix_overrides
            .as_ref()
            .map(|overrides| serde_json::json!(overrides).to_string());

        connection.execute(
            "UPDATE instance_settings SET max_bitrate_kbps = ?1, min_bitrate_kbps = ?2, bitrate_step_kbps = ?3, \
             allowed_resolutions = ?4, allowed_framerates = ?5, max_resolution = ?6, max_framerate = ?7, \
             bitrate_matrix_overrides = ?8, allow_custom_bitrate = ?9, updated_at = ?10",
            params![
                self.max_bitrate_kbps,
                self.min_bitrate_kbps,
                self.bitrate_step_kbps,
                join(&resolutions, ","),
                join(&self.allowed_framerates, ","),
                self.max_resolution,
                self.max_framerate,
                overrides,
                self.allow_custom_bitrate,
                clock::now(),
            ],
        )?;
        self.camera.save(connection)?;
        Ok(())
    }

    fn changed(self, change: ChangeStreaming) -> Result<Self, Refusal> {
        let number = |change, old, range, code| match change {
            Some(value) => whole(value, range, code),
            None => Ok(old),
        };
        let max_bitrate_kbps = number(
            change.max_bitrate_kbps,
            self.max_bitrate_kbps,
            500..=MAX_BITRATE,
            ErrorCode::StreamingMaxBitrateOutOfRange,
        )?;
        let min_bitrate_kbps = number(
            change.min_bitrate_kbps,
            self.min_bitrate_kbps,
            100..=MAX_BITRATE,
            ErrorCode::StreamingMinBitrateOutOfRange,
        )?;
        let bitrate_step_kbps = number(
            change.bitrate_step_kbps,
            self.bitrate_step_kbps,
            50..=5000,
            ErrorCode::StreamingBitrateStepOutOfRange,
        )?;

        let allowed_resolutions = match change.allowed_resolutions {
            Some(sent) => checked_resolutions(sent)?,
            None => self.allowed_resolutions,
        };
        let allowed_framerates = match change.allowed_framerates {
            Some(sent) => checked_framerates(&sent)?,
            None => self.allowed_framerates,
        };
        let max_resolution = checked_choice(
            change.max_resolution,
            self.max_resolution,
            RESOLUTIONS,
            ErrorCode::StreamingMaxResolutionInvalid,
        )?;
        let max_framerate = checked_choice(
            change.max_framerate,
            self.max_framerate,
            FRAMERATES,
            ErrorCode::StreamingMaxFramerateInvalid,
        )?;

        let camera = match change.camera {
            Some(change) => self.camera.changed(change)?,
            None => self.camera,
        };
        let bitrate_matrix_overrides = match change.bitrate_matrix_overrides.change() {
            Some(Some(sent)) => checked_overrides(sent)?,
            Some(None) => None,
            None => self.bitrate_matrix_overrides,
        };
        if min_bitrate_kbps >= max_bitrate_kbps {
            return Err(Refusal::new(ErrorCode::StreamingMinBitrateNotBelowMax));
        }

        Ok(Self {
            max_bitrate_kbps,
            min_bitrate_kbps,
            bitrate_step_kbps,
            allowed_resolutions,
            allowed_framerates,
            max_resolution,
            max_framerate,
            bitrate_matrix_overrides,
            allow_custom_bitrate: change
                .allow_custom_bitrate
                .unwrap_or(self.allow_custom_bitrate),
            camera,
        })
    }
}

fn name(resolution: &Resolution) -> String {
    match resolution {
        Resolution::Lines(lines) => lines.to_string(),
        Resolution::Native => NATIVE.to_owned(),
    }
}

fn resolutions_of(lines: Vec<i64>, native: bool) -> Vec<Resolution> {
    lines
        .into_iter()
        .map(Resolution::Lines)
        .chain(native.then_some(Resolution::Native))
        .collect()
}

fn checked_resolutions(mut sent: Vec<Value>) -> Result<Vec<Resolution>, Refusal> {
    if sent.is_empty() {
        return Err(Refusal::new(ErrorCode::StreamingResolutionsRequired));
    }

    let count = sent.len();
    sent.retain(|value| value != NATIVE);
    let has_native = sent.len() < count;
    let lines = chosen(&sent, RESOLUTIONS).map_err(|invalid| {
        Refusal::new(ErrorCode::StreamingResolutionsInvalid)
            .with("invalid", invalid)
            .with("allowed", format!("{}, {NATIVE}", join(RESOLUTIONS, ", ")))
    })?;
    Ok(resolutions_of(lines, has_native))
}

fn checked_framerates(sent: &[Value]) -> Result<Vec<i64>, Refusal> {
    if sent.is_empty() {
        return Err(Refusal::new(ErrorCode::StreamingFrameratesRequired));
    }

    chosen(sent, FRAMERATES).map_err(|invalid| {
        Refusal::new(ErrorCode::StreamingFrameratesInvalid)
            .with("invalid", invalid)
            .with("allowed", join(FRAMERATES, ", "))
    })
}

fn checked_choice(
    change: Option<f64>,
    old: i64,
    allowed: &[i64],
    code: ErrorCode,
) -> Result<i64, Refusal> {
    let refused = || Refusal::new(code).with("allowed", join(allowed, ", "));
    let Some(value) = change else {
        return Ok(old);
    };

    whole(value, 0..=i64::from(i32::MAX), code)
        .ok()
        .filter(|number| allowed.contains(number))
        .ok_or_else(refused)
}

/// Bitrates by `lines_framerate`. None at all is the same as `None`.
fn checked_overrides(sent: Value) -> Result<Option<BTreeMap<String, Number>>, Refusal> {
    let Value::Object(sent) = sent else {
        return Err(Refusal::new(ErrorCode::StreamingBitrateMatrixInvalid));
    };

    let mut overrides = BTreeMap::new();
    for (key, value) in sent {
        if !is_cell(&key) {
            return Err(Refusal::new(ErrorCode::StreamingBitrateMatrixKeyInvalid).with("key", key));
        }
        #[expect(clippy::cast_precision_loss, reason = "a million is exact")]
        let is_bitrate = |number: &f64| *number > 0.0 && *number <= MAX_BITRATE as f64;
        match value {
            Value::Number(number) if number.as_f64().as_ref().is_some_and(is_bitrate) => {
                overrides.insert(key, number);
            }
            _ => {
                return Err(Refusal::new(ErrorCode::StreamingBitrateMatrixValueInvalid)
                    .with("key", key)
                    .with("max", MAX_BITRATE));
            }
        }
    }
    Ok(Some(overrides).filter(|overrides| !overrides.is_empty()))
}

/// Whether this names a resolution and a framerate, such as `1080_60`.
fn is_cell(key: &str) -> bool {
    RESOLUTIONS
        .iter()
        .flat_map(|lines| FRAMERATES.iter().map(move |rate| format!("{lines}_{rate}")))
        .any(|cell| cell == key)
}
