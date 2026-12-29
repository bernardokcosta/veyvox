//! What admins decide about shared screens and cameras. Clients keep to it when they
//! send a picture.

use std::collections::BTreeMap;

use serde_json::{Number, Value};
use veyvox_domain::ids::UserId;
use veyvox_protocol::{
    ErrorCode,
    admin::{ChangeStreaming, FRAMERATES, RESOLUTIONS, Resolution, StreamingLimits},
};
use veyvox_store::{
    StoreError,
    rusqlite::{self, Connection, Row, params},
};

use super::{
    camera,
    numbers::{chosen, join, split, whole},
};
use crate::{App, Failure, Refusal, Result, clock};

const MAX_BITRATE: i64 = 1_000_000;
const NATIVE: &str = "native";

impl App {
    /// The limits, for everybody who is signed in.
    ///
    /// # Errors
    ///
    /// Fails if they cannot be read.
    pub async fn streaming_limits(&self) -> Result<StreamingLimits> {
        Ok(self.store.read(load).await?)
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
                let limits = changed(load(write)?, change)?;
                save(&limits, write)?;
                Ok::<_, Failure>(limits)
            })
            .await
    }
}

fn load(connection: &Connection) -> Result<StreamingLimits, StoreError> {
    let limits = connection.query_row(
        &format!(
            "SELECT max_bitrate_kbps, min_bitrate_kbps, bitrate_step_kbps, allowed_resolutions, \
             allowed_framerates, max_resolution, max_framerate, bitrate_matrix_overrides, \
             allow_custom_bitrate, {} FROM instance_settings",
            camera::COLUMNS
        ),
        [],
        read,
    )?;
    Ok(limits)
}

fn read(row: &Row<'_>) -> rusqlite::Result<StreamingLimits> {
    let resolutions: String = row.get("allowed_resolutions")?;
    let has_native = resolutions.split(',').any(|text| text.trim() == NATIVE);
    let framerates: String = row.get("allowed_framerates")?;
    let overrides: Option<String> = row.get("bitrate_matrix_overrides")?;

    Ok(StreamingLimits {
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
        camera: camera::read(row)?,
    })
}

fn save(limits: &StreamingLimits, connection: &Connection) -> Result<()> {
    let resolutions: Vec<_> = limits.allowed_resolutions.iter().map(name).collect();
    let overrides = limits
        .bitrate_matrix_overrides
        .as_ref()
        .map(|overrides| serde_json::json!(overrides).to_string());

    connection.execute(
        "UPDATE instance_settings SET max_bitrate_kbps = ?1, min_bitrate_kbps = ?2, bitrate_step_kbps = ?3, \
         allowed_resolutions = ?4, allowed_framerates = ?5, max_resolution = ?6, max_framerate = ?7, \
         bitrate_matrix_overrides = ?8, allow_custom_bitrate = ?9, updated_at = ?10",
        params![
            limits.max_bitrate_kbps,
            limits.min_bitrate_kbps,
            limits.bitrate_step_kbps,
            join(&resolutions, ","),
            join(&limits.allowed_framerates, ","),
            limits.max_resolution,
            limits.max_framerate,
            overrides,
            limits.allow_custom_bitrate,
            clock::now(),
        ],
    )?;
    camera::save(&limits.camera, connection)?;
    Ok(())
}

fn changed(old: StreamingLimits, change: ChangeStreaming) -> Result<StreamingLimits, Refusal> {
    let number = |change, before, range, code| match change {
        Some(value) => whole(value, range, code),
        None => Ok(before),
    };
    let max_bitrate_kbps = number(
        change.max_bitrate_kbps,
        old.max_bitrate_kbps,
        500..=MAX_BITRATE,
        ErrorCode::StreamingMaxBitrateOutOfRange,
    )?;
    let min_bitrate_kbps = number(
        change.min_bitrate_kbps,
        old.min_bitrate_kbps,
        100..=MAX_BITRATE,
        ErrorCode::StreamingMinBitrateOutOfRange,
    )?;
    let bitrate_step_kbps = number(
        change.bitrate_step_kbps,
        old.bitrate_step_kbps,
        50..=5000,
        ErrorCode::StreamingBitrateStepOutOfRange,
    )?;

    let allowed_resolutions = match change.allowed_resolutions {
        Some(sent) => checked_resolutions(sent)?,
        None => old.allowed_resolutions,
    };
    let allowed_framerates = match change.allowed_framerates {
        Some(sent) => checked_framerates(&sent)?,
        None => old.allowed_framerates,
    };
    let max_resolution = checked_choice(
        change.max_resolution,
        old.max_resolution,
        RESOLUTIONS,
        ErrorCode::StreamingMaxResolutionInvalid,
    )?;
    let max_framerate = checked_choice(
        change.max_framerate,
        old.max_framerate,
        FRAMERATES,
        ErrorCode::StreamingMaxFramerateInvalid,
    )?;

    let camera = match change.camera {
        Some(change) => camera::changed(old.camera, change)?,
        None => old.camera,
    };
    let bitrate_matrix_overrides = match change.bitrate_matrix_overrides.change() {
        Some(Some(sent)) => checked_overrides(sent)?,
        Some(None) => None,
        None => old.bitrate_matrix_overrides,
    };
    if min_bitrate_kbps >= max_bitrate_kbps {
        return Err(Refusal::new(ErrorCode::StreamingMinBitrateNotBelowMax));
    }

    Ok(StreamingLimits {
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
            .unwrap_or(old.allow_custom_bitrate),
        camera,
    })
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
