//! What admins decide about shared screens and cameras. Everybody is told, because it is
//! the clients that keep to it.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Number, Value};

use crate::Patch;

/// Heights a picture can be limited to.
pub const RESOLUTIONS: &[i64] = &[540, 720, 1080, 1440, 2160];
/// Pictures per second it can be limited to.
pub const FRAMERATES: &[i64] = &[30, 45, 60, 75, 90, 120];

/// How large a shared screen may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Resolution {
    /// So many lines.
    Lines(i64),
    /// As large as it is, on the wire `native`.
    #[serde(with = "native")]
    Native,
}

/// How [`Resolution::Native`] is written.
mod native {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    const NAME: &str = "native";

    pub(super) fn serialize<S: Serializer>(serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(NAME)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<(), D::Error> {
        let name = String::deserialize(deserializer)?;
        if name == NAME {
            Ok(())
        } else {
            Err(D::Error::custom("neither lines nor native"))
        }
    }
}

/// `GET /settings/streaming`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct ChangeStreaming {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_bitrate_kbps: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_bitrate_kbps: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bitrate_step_kbps: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed_resolutions: Option<Vec<Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed_framerates: Option<Vec<Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_resolution: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_framerate: Option<f64>,
    #[serde(skip_serializing_if = "Patch::is_keep")]
    pub bitrate_matrix_overrides: Patch<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_custom_bitrate: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera: Option<ChangeCamera>,
}

/// Whether people choose how their camera looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CameraMode {
    /// Everybody's camera is as the admins decided.
    Fixed,
    /// Everybody chooses, within the limits.
    UserChoice,
}

/// The limits of cameras.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct ChangeCamera {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_resolution: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_framerate: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_bitrate_kbps: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed_resolutions: Option<Vec<Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed_framerates: Option<Vec<Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_bitrate_kbps: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_bitrate_kbps: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_custom_bitrate: Option<bool>,
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use serde_json::json;

    use super::*;

    #[rstest]
    #[case(json!(1080), Resolution::Lines(1080))]
    #[case(json!("native"), Resolution::Native)]
    fn a_size_is_lines_or_the_word_for_all_of_it(
        #[case] written: Value,
        #[case] resolution: Resolution,
    ) {
        assert_eq!(serde_json::to_value(resolution).unwrap(), written);
        assert_eq!(
            serde_json::from_value::<Resolution>(written).unwrap(),
            resolution
        );
        assert!(serde_json::from_value::<Resolution>(json!("large")).is_err());
    }
}
