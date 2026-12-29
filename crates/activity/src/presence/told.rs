//! What a program tells about itself.

use serde::Serialize;
use serde_json::{Map, Value};
use veyvox_protocol::{Activity, ActivityAssets, ActivityKind, ActivityTimestamps};

use crate::text::cut;

const LONGEST_TEXT: usize = 128;
const LONGEST_ADDRESS: usize = 512;
/// Times are in seconds. Those that are at least this are in milliseconds already.
const MILLISECONDS_FROM: f64 = 1e12;
/// No clock says more, and no number that is a time loses anything below it.
const LAST_TIME: f64 = 1e15;

/// An activity as a program tells it, cut to what the server takes.
///
/// Buttons, parties and secrets are not read: with those others could join a game, which
/// is not for everybody who sees the activity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Told {
    #[serde(rename = "type")]
    pub(crate) kind: ActivityKind,
    /// Many programs leave it out, as it is known by their id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    details: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    timestamps: Option<ActivityTimestamps>,
    #[serde(skip_serializing_if = "Option::is_none")]
    assets: Option<ActivityAssets>,
}

impl Told {
    pub(super) fn read(activity: &Map<String, Value>) -> Self {
        let text = |name| text(activity.get(name));

        Self {
            kind: kind(activity.get("type")),
            name: text("name"),
            details: text("details"),
            state: text("state"),
            timestamps: activity.get("timestamps").and_then(times),
            assets: activity.get("assets").and_then(assets),
        }
    }

    /// The activity others see, by a name that was found out.
    pub(crate) fn called(self, name: String) -> Activity {
        Activity {
            details: self.details,
            state: self.state,
            timestamps: self.timestamps,
            assets: self.assets,
            ..Activity::new(self.kind, name)
        }
    }
}

fn kind(value: Option<&Value>) -> ActivityKind {
    let number = value.and_then(Value::as_u64);
    let name = value.and_then(Value::as_str);

    match (number, name) {
        (Some(1), _) | (_, Some("streaming")) => ActivityKind::Streaming,
        (Some(2), _) | (_, Some("listening")) => ActivityKind::Listening,
        (Some(3), _) | (_, Some("watching")) => ActivityKind::Watching,
        _ => ActivityKind::Playing,
    }
}

fn text(value: Option<&Value>) -> Option<String> {
    let text = cut(value?.as_str()?, LONGEST_TEXT);
    (!text.is_empty()).then_some(text)
}

fn times(value: &Value) -> Option<ActivityTimestamps> {
    let time = |name| {
        let time = value.get(name)?.as_f64()?;
        let time = if time < MILLISECONDS_FROM {
            time * 1000.0
        } else {
            time
        };
        #[expect(clippy::cast_possible_truncation, reason = "it is in range")]
        (time > 0.0 && time < LAST_TIME).then_some(time as i64)
    };
    let times = ActivityTimestamps {
        start: time("start"),
        end: time("end"),
    };

    (times != ActivityTimestamps::default()).then_some(times)
}

/// Libraries write these names in both ways.
fn assets(value: &Value) -> Option<ActivityAssets> {
    let either = |one, other| value.get(one).or_else(|| value.get(other));
    let assets = ActivityAssets {
        large_image: picture(either("large_image", "largeImage")),
        large_text: text(either("large_text", "largeText")),
        small_image: picture(either("small_image", "smallImage")),
        small_text: text(either("small_text", "smallText")),
    };

    (assets != ActivityAssets::default()).then_some(assets)
}

/// The address of a picture. Names of pictures that a program left with Discord are none:
/// only Discord knows them, and it is not asked.
fn picture(value: Option<&Value>) -> Option<String> {
    let address = value?.as_str()?.trim();
    let scheme = address.split_once("://")?.0.to_lowercase();
    let is_picture =
        matches!(scheme.as_str(), "http" | "https") && address.len() <= LONGEST_ADDRESS;

    is_picture.then(|| address.to_owned())
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use serde_json::json;

    use super::*;

    fn told(value: &Value) -> Value {
        let told = Told::read(value.as_object().expect("an object"));
        serde_json::to_value(told).expect("JSON")
    }

    #[test]
    fn what_a_game_tells_is_kept() {
        let game = json!({
            "name": " osu! ",
            "details": "Artist - Song [Insane]",
            "state": "Clicking circles",
            "timestamps": {"start": 1_700_000_000, "end": 1_700_000_100_000_i64},
            "assets": {
                "large_image": "https://example.com/cover.jpg",
                "largeText": "alice (rank #1)",
                "small_image": "mode_0",
                "small_text": "osu!"
            },
            "buttons": [{"label": "Join", "url": "https://example.com"}],
            "party": {"id": "1", "size": [1, 4]},
            "secrets": {"join": "secret"}
        });

        let expected = json!({
            "type": "playing",
            "name": "osu!",
            "details": "Artist - Song [Insane]",
            "state": "Clicking circles",
            "timestamps": {"start": 1_700_000_000_000_i64, "end": 1_700_000_100_000_i64},
            "assets": {
                "largeImage": "https://example.com/cover.jpg",
                "largeText": "alice (rank #1)",
                "smallText": "osu!"
            }
        });
        assert_eq!(told(&game), expected);
    }

    #[rstest]
    #[case(json!(0), "playing")]
    #[case(json!(1), "streaming")]
    #[case(json!(2), "listening")]
    #[case(json!(3), "watching")]
    #[case(json!(5), "playing")]
    #[case(json!("listening"), "listening")]
    #[case(json!("competing"), "playing")]
    #[case(json!(null), "playing")]
    fn kinds_are_numbers_or_names(#[case] kind: Value, #[case] expected: &str) {
        assert_eq!(told(&json!({"type": kind})), json!({"type": expected}));
    }

    #[rstest]
    #[case::wrong_types(json!({"name": 5, "details": [], "state": {}, "timestamps": 1, "assets": "x"}))]
    #[case::nothing_in_them(json!({"name": "  ", "timestamps": {}, "assets": {}}))]
    #[case::no_times(json!({"timestamps": {"start": 0, "end": -5}}))]
    #[case::far_in_the_future(json!({"timestamps": {"start": 1e300, "end": "soon"}}))]
    #[case::names_of_pictures(json!({"assets": {"large_image": "logo", "small_image": "mp:external/x"}}))]
    #[case::long_address(json!({"assets": {"large_image": format!("https://example.com/{}", "x".repeat(512))}}))]
    fn what_makes_no_sense_is_left_out(#[case] activity: Value) {
        assert_eq!(told(&activity), json!({"type": "playing"}));
    }

    #[test]
    fn a_wrong_time_does_not_take_the_other_with_it() {
        let activity = json!({"timestamps": {"start": 1_700_000_000, "end": 0}});

        let timestamps = json!({"start": 1_700_000_000_000_i64});
        assert_eq!(told(&activity)["timestamps"], timestamps);
    }

    #[test]
    fn long_texts_are_cut_between_letters() {
        let told = told(&json!({"details": "🎮".repeat(200)}));

        assert_eq!(told["details"], json!("🎮".repeat(64)));
    }
}
