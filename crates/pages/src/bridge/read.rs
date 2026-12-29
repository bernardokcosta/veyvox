//! Reads what a game says. Whatever is not as it should be is left out, as if it had not
//! been said.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::{
    question,
    sound::{Effect, Music, Source, Track},
};
use crate::{
    engine::{Endpoint, Orientation, Presentation, Question},
    realtime::{Data, Parcel, To, Way},
};

/// The longest name of anything a game names, in UTF-16 units.
const MAX_NAME: usize = 128;
/// The longest `KeyboardEvent.code`.
const MAX_KEY_CODE: usize = 32;
/// The keys a game can say it uses.
const MAX_KEYS: usize = 128;
const MAX_PATH: usize = 256;
/// The people a message can be for: every seat there is.
const MAX_RECIPIENTS: usize = 64;
const AUDIO_FILES: [&str; 4] = [".ogg", ".mp3", ".wav", ".webm"];

type Message = Map<String, Value>;

/// What a game says.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Said {
    Ready,
    Ask(Question),
    /// A question that nobody answers.
    BadQuestion(String),
    Read {
        request_id: String,
        key: String,
    },
    Keep {
        request_id: Option<String>,
        key: String,
        value: Option<String>,
    },
    Play(Effect),
    Music(Music),
    Leave,
    Minimize,
    Open {
        request_id: String,
        port: bool,
    },
    Send(Parcel),
    Close,
    Key(String, bool),
    Keys(Vec<String>),
    Present(Presentation),
}

/// Whether there is something, and not more than this, as JavaScript counts.
pub(super) fn is_short(text: &str, longest: usize) -> bool {
    !text.is_empty() && text.encode_utf16().count() <= longest
}

fn text(message: &Message, name: &str) -> Option<String> {
    message.get(name)?.as_str().map(ToOwned::to_owned)
}

fn short(message: &Message, name: &str, longest: usize) -> Option<String> {
    text(message, name).filter(|text| is_short(text, longest))
}

fn is_true(message: &Message, name: &str) -> bool {
    message.get(name) == Some(&Value::Bool(true))
}

/// How loud something is, or `otherwise` if it does not say.
fn volume(message: &Message, otherwise: f64) -> f64 {
    message
        .get("volume")
        .and_then(Value::as_f64)
        .map_or(otherwise, |volume| volume.clamp(0.0, 1.0))
}

/// Whether this names a sound in the folder of the game, and nothing else.
pub(super) fn is_audio_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let is_plain = !path.contains(['\\', '\0', '?', '#'])
        && !path.contains("://")
        && !["%2e", "%2f", "%5c"].iter().any(|it| lower.contains(it));
    let has_drive = matches!(path.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic());
    let has_parts = path.split('/').all(|part| !matches!(part, "" | "." | ".."));
    is_short(path, MAX_PATH)
        && is_plain
        && !has_drive
        && has_parts
        && AUDIO_FILES.iter().any(|ending| lower.ends_with(ending))
}

fn audio_path(message: &Message) -> Option<String> {
    text(message, "assetPath").filter(|path| is_audio_path(path))
}

impl Said {
    /// Reads one, with the bytes that belong to it.
    pub(super) fn read(message: Message, bytes: Option<Vec<u8>>) -> Option<Self> {
        let kind = text(&message, "type")?;
        Some(match kind.strip_prefix("game:")? {
            "ready" => Self::Ready,
            "api_request" => read_question(message)?,
            "storage_get" => Self::Read {
                request_id: text(&message, "requestId")?,
                key: text(&message, "key")?,
            },
            "storage_set" => Self::Keep {
                request_id: text(&message, "requestId"),
                key: text(&message, "key")?,
                value: match message.get("value") {
                    Some(Value::Null) => None,
                    Some(Value::String(value)) => Some(value.clone()),
                    Some(value) => Some(value.to_string()),
                    None => return None,
                },
            },
            "audio_play_sfx" => {
                let source = short(&message, "sfxId", MAX_NAME)
                    .map(Source::Registered)
                    .or_else(|| audio_path(&message).map(Source::File))?;
                Self::Play(Effect {
                    source,
                    volume: volume(&message, 1.0),
                })
            }
            "audio_music_play" => Self::Music(Music::Play(Track {
                path: audio_path(&message)?,
                volume: volume(&message, 1.0),
                is_loop: message.get("loop") != Some(&Value::Bool(false)),
            })),
            "audio_music_pause" => Self::Music(Music::Pause),
            "audio_music_volume" => Self::Music(Music::Volume(volume(&message, 0.0))),
            "leave_room" => Self::Leave,
            "minimize" => Self::Minimize,
            "realtime_open" => Self::Open {
                request_id: short(&message, "requestId", MAX_NAME)?,
                port: is_true(&message, "port"),
            },
            "realtime_send" => Self::Send(read_parcel(&message, bytes)?),
            "realtime_close" => Self::Close,
            "key_event" => Self::Key(
                short(&message, "code", MAX_KEY_CODE)?,
                message.get("down")?.as_bool()?,
            ),
            "set_keys" => {
                let codes = message.get("codes")?.as_array()?.iter().take(MAX_KEYS);
                Self::Keys(
                    codes
                        .filter_map(Value::as_str)
                        .filter(|code| is_short(code, MAX_KEY_CODE))
                        .map(ToOwned::to_owned)
                        .collect(),
                )
            }
            "set_presentation" => Self::Present(Presentation {
                is_immersive: is_true(&message, "immersive"),
                orientation: message
                    .get("orientation")
                    .and_then(|it| serde_json::from_value(it.clone()).ok())
                    .unwrap_or(Orientation::Any),
                keep_awake: is_true(&message, "keepAwake"),
            }),
            _ => return None,
        })
    }
}

fn read_question(mut message: Message) -> Option<Said> {
    let request_id = text(&message, "requestId")?;
    let endpoint = text(&message, "endpoint").unwrap_or_default();
    let method = text(&message, "method").unwrap_or_default();
    let endpoint = match (endpoint.as_str(), method.as_str()) {
        ("state", "GET") => Endpoint::State,
        ("command", "POST") => Endpoint::Command,
        ("ranking", "GET") => Endpoint::Ranking,
        _ => return Some(Said::BadQuestion(request_id)),
    };
    let query = match message.remove("query") {
        Some(Value::Object(query)) => query
            .into_iter()
            .filter_map(|(name, value)| match value {
                Value::String(value) => Some((name, value)),
                _ => None,
            })
            .collect(),
        _ => BTreeMap::new(),
    };
    let body = message.remove("body");
    Some(Said::Ask(question(request_id, endpoint, query, body)))
}

fn read_parcel(message: &Message, bytes: Option<Vec<u8>>) -> Option<Parcel> {
    let to = match message.get("to")? {
        Value::String(to) if to == "all" => To::All,
        Value::String(to) if to == "game" => To::Game,
        Value::Array(people) => To::People(
            people
                .iter()
                .take(MAX_RECIPIENTS)
                .map(|person| person.as_str().unwrap_or_default().to_owned())
                .collect(),
        ),
        _ => return None,
    };
    let way = match message.get("channel")?.as_str()? {
        "fast" => Way::Fast,
        "reliable" => Way::Reliable,
        _ => return None,
    };
    let data = match (message.get("data"), bytes) {
        (Some(Value::String(text)), _) => Data::Text(text.clone()),
        (_, Some(bytes)) => Data::Bytes(bytes),
        _ => return None,
    };
    Some(Parcel { to, way, data })
}
