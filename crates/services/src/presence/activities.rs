//! What a client reports is not trusted: an activity with a wrong name or kind
//! spoils the report, a wrong detail is left out.

use serde_json::Value;
use veyvox_protocol::{Activity, ActivityAssets, ActivityPlayback, ActivityTimestamps};

const MAX_ACTIVITIES: usize = 5;
const MAX_TEXT: usize = 128;
const MAX_URL: usize = 512;
/// 2100-01-01.
const MAX_TIME: i64 = 4_102_444_800_000;
const MAX_PLAYBACK_MS: i64 = 7 * 24 * 60 * 60 * 1000;

pub(super) fn parse(reported: &[Value]) -> Option<Vec<Activity>> {
    if reported.len() > MAX_ACTIVITIES {
        return None;
    }
    reported.iter().map(parse_one).collect()
}

fn parse_one(reported: &Value) -> Option<Activity> {
    let name = reported.get("name")?.as_str()?;
    if name.trim().is_empty() || length(name) > MAX_TEXT {
        return None;
    }

    Some(Activity {
        kind: serde_json::from_value(reported.get("type")?.clone()).ok()?,
        name: name.trim().to_owned(),
        details: text(reported, "details", MAX_TEXT).map(|text| text.trim().to_owned()),
        state: text(reported, "state", MAX_TEXT).map(|text| text.trim().to_owned()),
        url: text(reported, "url", MAX_URL)
            .filter(|url| url.starts_with("https://") || url.starts_with("http://")),
        timestamps: reported.get("timestamps").and_then(timestamps),
        playback: reported.get("playback").and_then(playback),
        assets: reported.get("assets").and_then(assets),
    })
}

fn timestamps(reported: &Value) -> Option<ActivityTimestamps> {
    let start = number(reported, "start", MAX_TIME);
    let end = number(reported, "end", MAX_TIME);
    (start.is_some() || end.is_some()).then_some(ActivityTimestamps { start, end })
}

fn playback(reported: &Value) -> Option<ActivityPlayback> {
    let position_ms = number(reported, "positionMs", MAX_PLAYBACK_MS)?;
    let duration_ms =
        number(reported, "durationMs", MAX_PLAYBACK_MS).filter(|duration| *duration > 0);
    Some(ActivityPlayback {
        position_ms: position_ms.min(duration_ms.unwrap_or(i64::MAX)),
        duration_ms,
    })
}

fn assets(reported: &Value) -> Option<ActivityAssets> {
    let assets = ActivityAssets {
        large_image: text(reported, "largeImage", MAX_URL),
        large_text: text(reported, "largeText", MAX_TEXT),
        small_image: text(reported, "smallImage", MAX_URL),
        small_text: text(reported, "smallText", MAX_TEXT),
    };
    let none = ActivityAssets {
        large_image: None,
        large_text: None,
        small_image: None,
        small_text: None,
    };
    (assets != none).then_some(assets)
}

fn text(reported: &Value, field: &str, max: usize) -> Option<String> {
    reported
        .get(field)?
        .as_str()
        .filter(|text| length(text) <= max)
        .map(str::to_owned)
}

/// As JavaScript counts, which is what the clients check with.
fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "the range is checked first"
)]
fn number(reported: &Value, field: &str, max: i64) -> Option<i64> {
    let number = reported.get(field)?.as_f64()?;
    #[expect(clippy::cast_precision_loss, reason = "the limits are far below 2^53")]
    let is_in_range = (0.0..=max as f64).contains(&number);
    is_in_range.then_some(number as i64)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_report_is_read_and_cut_to_what_is_known() {
        let parsed = parse(&[json!({
            "type": "playing", "name": " Chess ", "details": "ranked", "url": "javascript:alert(1)",
            "playback": { "positionMs": 9000, "durationMs": 5000 }, "assets": { "largeImage": 5 }, "extra": true,
        })])
        .unwrap();

        assert_eq!(
            serde_json::to_value(parsed).unwrap(),
            json!([{
                "type": "playing", "name": "Chess", "details": "ranked",
                "playback": { "positionMs": 5000, "durationMs": 5000 },
            }]),
        );
    }

    #[test]
    fn a_wrong_name_or_kind_spoils_the_report() {
        for wrong in [
            json!({ "type": "sleeping", "name": "x" }),
            json!({ "type": "playing", "name": "  " }),
            json!({ "type": "playing", "name": "x".repeat(MAX_TEXT + 1) }),
            json!("playing"),
        ] {
            assert_eq!(
                parse(&[json!({ "type": "playing", "name": "x" }), wrong]),
                None
            );
        }
    }

    #[test]
    fn too_many_activities_are_refused() {
        let one = json!({ "type": "playing", "name": "x" });

        assert!(parse(&vec![one.clone(); MAX_ACTIVITIES]).is_some());
        assert!(parse(&vec![one; MAX_ACTIVITIES + 1]).is_none());
    }
}
