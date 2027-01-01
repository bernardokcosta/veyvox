//! Takes over what the client before this one kept in its pages, which was not written in
//! Rust: who somebody is, what they chose, and what they began to write.
//!
//! Nothing of it is ever logged, as the session is among it.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
use veyvox_call::settings::CallSettings;
use veyvox_client::{Origin, Token};
use veyvox_domain::ids::{ConversationId, UserId};

use crate::{
    calls::Choices,
    games::adopted_values,
    keys::Keybind,
    settings::{self, Settings, Theme},
    talk::adopted_drafts,
};

/// What was chosen for calls. It was for everybody on the device, and goes to each account
/// that has chosen nothing yet.
pub(crate) const CALLS: &str = "adopted-calls";
pub(crate) const CALL_VIEW: &str = "adopted-call-view";

/// What there was, as this client keeps it. It has no `Debug`, so that nobody logs it.
pub struct Adopted {
    /// Names and texts for [`Host::save`](crate::Host::save). The last one says that
    /// everything is there.
    pub texts: Vec<(String, String)>,
    /// What proves who somebody is at the server.
    pub session: Option<Token>,
}

/// Which device this is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device {
    /// The same browser as before: microphones and cameras have the same names.
    Same,
    /// A program in place of a browser, which has other names for them.
    Other,
}

/// Whether somebody has used this client already. They keep what they have.
#[must_use]
pub fn is_new(read: impl Fn(&str) -> Option<String>) -> bool {
    read(settings::NAME).is_none()
}

/// Translates what was kept for a server. `pages` is what its pages find in `localStorage`,
/// and `language` the one that was chosen outside of them.
#[must_use]
pub fn adopt(
    server: &Origin,
    pages: &BTreeMap<String, String>,
    language: Option<String>,
    device: Device,
) -> Adopted {
    let pages = Pages(pages);
    let layout = pages.state("veyvox-ui-settings");
    let width = |name| number(&layout, name).and_then(|width| u16::try_from(width).ok());
    let voice = pages.state("veyvox-voice-settings");
    let theme = pages.state("veyvox-theme");
    let settings = Settings {
        server: Some(server.to_string()),
        language: pages
            .text("veyvox-language")
            .or(language)
            .filter(|language| language != "auto"),
        theme: member(&theme, "preference").unwrap_or(Theme::Auto),
        left_width: width("leftPanelWidth"),
        right_width: width("rightPanelWidth"),
        is_right_closed: flag(&layout, "memberListOpen") == Some(false),
        scale: member(&pages.state("veyvox-interface-scale"), "scale").unwrap_or_default(),
        without_notices: pages
            .text("veyvox_notifications")
            .is_some_and(|it| it != "1"),
        every_message_sounds: flag(&voice, "messageSoundAllChannels") == Some(true),
        keybinds: keybinds(&pages.state("veyvox-keybinds")),
        accepted_terms: BTreeMap::new(),
        without_reports: BTreeSet::new(),
    };

    let mut texts = drafts(server, &pages.state("composerStore@v1"));
    texts.extend(games(pages.0));
    if voice.is_object() {
        texts.extend(written(CALLS, &calls(&voice, device)));
        texts.extend(written(CALL_VIEW, &call_view(&voice)));
    }
    texts.extend(written(settings::NAME, &settings));
    Adopted {
        texts,
        session: pages
            .text("veyvox_token")
            .filter(|token| !token.is_empty())
            .map(Token::new),
    }
}

/// What the pages of a server kept.
struct Pages<'a>(&'a BTreeMap<String, String>);

impl Pages<'_> {
    fn text(&self, name: &str) -> Option<String> {
        self.0.get(name).cloned()
    }

    /// What a store wrote down, without the wrapping. `null` if there is nothing.
    fn state(&self, name: &str) -> Value {
        let store = self.text(name);
        let store: Option<Value> = store.and_then(|store| serde_json::from_str(&store).ok());
        store.map_or(Value::Null, |mut store| store["state"].take())
    }
}

fn written(name: &str, value: &impl Serialize) -> Option<(String, String)> {
    let text = serde_json::to_string(value).ok()?;
    Some((name.to_owned(), text))
}

/// What is under a name, if it is what it should be.
fn member<T: DeserializeOwned>(state: &Value, name: &str) -> Option<T> {
    serde_json::from_value(state.get(name)?.clone()).ok()
}

fn flag(state: &Value, name: &str) -> Option<bool> {
    member(state, name)
}

/// Sliders wrote numbers with a point.
fn number(state: &Value, name: &str) -> Option<i64> {
    let number = state.get(name)?.as_f64()?.round();
    #[expect(clippy::cast_possible_truncation, reason = "it is checked")]
    (number.abs() < 1e9).then_some(number as i64)
}

fn percent(state: &Value, name: &str) -> Option<u16> {
    u16::try_from(number(state, name)?).ok()
}

/// How calls sounded and were sent. What cannot be read is as usual.
fn calls(voice: &Value, device: Device) -> CallSettings {
    let usual = CallSettings::default();
    let named = |name| -> Option<String> { member(voice, name).filter(|_| device == Device::Same) };
    let mut volumes: BTreeMap<UserId, u16> = BTreeMap::new();
    let of_people = |name: &str| {
        let people = voice.get(name).and_then(Value::as_object);
        people.into_iter().flatten().filter_map(|(id, value)| {
            let id = id.parse().ok().map(UserId::new)?;
            Some((id, value))
        })
    };
    for (id, volume) in of_people("participantVolumes") {
        volumes.extend(volume.as_f64().and_then(|_| {
            let volume = u16::try_from(volume.as_u64()?).ok()?;
            Some((id, volume))
        }));
    }
    let silent = of_people("participantMutes").filter(|(_, it)| it.as_bool() == Some(true));
    volumes.extend(silent.map(|(id, _)| (id, 0)));

    // Whether noise was taken out is left behind: that was another filter, and who turned it off
    // did not know this one.
    let mut settings = CallSettings {
        microphone: named("inputDeviceId"),
        speakers: named("outputDeviceId"),
        camera: named("cameraDeviceId"),
        input_volume: percent(voice, "inputVolume").unwrap_or(usual.input_volume),
        output_volume: percent(voice, "outputVolume").unwrap_or(usual.output_volume),
        echo_cancellation: flag(voice, "echoCancellation").unwrap_or(usual.echo_cancellation),
        auto_gain_control: flag(voice, "autoGainControl").unwrap_or(usual.auto_gain_control),
        gate: flag(voice, "voiceGateEnabled").unwrap_or(usual.gate),
        gate_threshold_db: member(voice, "voiceGateThresholdDb").unwrap_or(usual.gate_threshold_db),
        camera_quality: member(voice, "cameraConfig").unwrap_or(usual.camera_quality),
        screen: member(voice, "screenShareConfig").unwrap_or(usual.screen),
        receive: member(voice, "receiveVideoMode").unwrap_or(usual.receive),
        attenuation: flag(voice, "streamAttenuationEnabled").unwrap_or(usual.attenuation),
        attenuation_strength: number(voice, "streamAttenuationStrength")
            .and_then(|strength| u8::try_from(strength).ok())
            .unwrap_or(usual.attenuation_strength),
        ..CallSettings::default()
    };
    for (id, volume) in volumes {
        settings.set_volume_of(id, volume);
    }
    settings
}

/// How calls looked. What cannot be read is as usual.
fn call_view(voice: &Value) -> Choices {
    let usual = Choices::default();
    let own_view = voice.get("ownViewHidden").unwrap_or(&Value::Null);
    let mut choices = Choices {
        is_muted: flag(voice, "isMuted").unwrap_or(usual.is_muted),
        is_deafened: flag(voice, "isDeafened").unwrap_or(usual.is_deafened),
        layout: member(voice, "voiceLayout").unwrap_or(usual.layout),
        remembers_own_view: flag(voice, "ownViewRemembered").unwrap_or(usual.remembers_own_view),
        only_pictures: flag(voice, "hideNonVideoParticipants").unwrap_or(usual.only_pictures),
        floats: flag(voice, "pipEnabled").unwrap_or(usual.floats),
        asks_to_join: flag(voice, "voiceJoinConfirmEnabled").unwrap_or(usual.asks_to_join),
        click_delay: percent(voice, "voiceJoinClickDelayMs").unwrap_or(usual.click_delay),
        effects_volume: percent(voice, "soundEffectVolume").unwrap_or(usual.effects_volume),
        ..Choices::default()
    };
    choices.own_view.hides_tile = flag(own_view, "tile") == Some(true);
    choices.own_view.hides_screen = flag(own_view, "screen") == Some(true);
    choices
}

/// The ones whose keys are all known. Half of them would be other keys.
fn keybinds(state: &Value) -> Vec<Keybind> {
    let keybinds = state.get("keybinds").and_then(Value::as_array);
    keybinds.into_iter().flatten().filter_map(keybind).collect()
}

fn keybind(old: &Value) -> Option<Keybind> {
    let keys = old.get("keys")?.as_array()?.iter();
    let mut keys: Vec<String> = keys
        .map(|key| {
            let number = key.as_u64()?;
            let code = CODES.iter().find(|code| u64::from(hash(code)) == number)?;
            Some((*code).to_owned())
        })
        .collect::<Option<_>>()?;
    keys.sort_unstable();
    let button = match old.get("mouseButton").and_then(Value::as_u64) {
        None => None,
        Some(button @ 3..=5) => u8::try_from(button).ok(),
        Some(_) => return None,
    };
    if keys.is_empty() && button.is_none() {
        return None;
    }
    Some(Keybind {
        action: member(old, "actionId")?,
        keys,
        button,
        label: member(old, "displayLabel")?,
    })
}

/// How each key was made a number out of its name, known as djb2.
fn hash(name: &str) -> u32 {
    name.bytes().fold(5381, |hash: u32, letter| {
        hash.wrapping_mul(33).wrapping_add(u32::from(letter))
    })
}

/// Those of every account, each under its name. The old names have the server, the person
/// and the conversation in them.
fn drafts(server: &Origin, state: &Value) -> Vec<(String, String)> {
    let states = state.get("states").and_then(Value::as_array);
    let drafts = states.into_iter().flatten().filter_map(|entry| {
        let (name, draft) = (entry.get(0)?.as_str()?, entry.get(1)?);
        let [of, user, conversation]: [String; 3] = serde_json::from_str(name).ok()?;
        let text: String = member(draft, "draftText")?;
        let is_wanted = of == server.to_string() && !text.trim().is_empty();
        let user = UserId::new(user.parse().ok()?);
        let conversation = ConversationId::new(conversation.parse().ok()?);
        is_wanted.then_some((user, conversation, text))
    });
    let mut accounts: BTreeMap<UserId, BTreeMap<ConversationId, String>> = BTreeMap::new();
    for (user, conversation, text) in drafts {
        accounts.entry(user).or_default().insert(conversation, text);
    }
    accounts
        .into_iter()
        .filter_map(|(user, texts)| adopted_drafts(server, user, texts))
        .collect()
}

/// What games kept. Each of their names has the game in it: `veyvox-game-pref:juno:volume`.
fn games(pages: &BTreeMap<String, String>) -> Vec<(String, String)> {
    let mut games: BTreeMap<&str, BTreeMap<String, String>> = BTreeMap::new();
    for (name, value) in pages {
        let of_game = name.strip_prefix("veyvox-game-pref:");
        if let Some((game, key)) = of_game.and_then(|name| name.split_once(':')) {
            let values = games.entry(game).or_default();
            values.insert(key.to_owned(), value.clone());
        }
    }
    games
        .into_iter()
        .filter_map(|(game, values)| adopted_values(game, &values))
        .collect()
}

/// Every key that could be chosen.
pub const CODES: &[&str] = &[
    "KeyA",
    "KeyB",
    "KeyC",
    "KeyD",
    "KeyE",
    "KeyF",
    "KeyG",
    "KeyH",
    "KeyI",
    "KeyJ",
    "KeyK",
    "KeyL",
    "KeyM",
    "KeyN",
    "KeyO",
    "KeyP",
    "KeyQ",
    "KeyR",
    "KeyS",
    "KeyT",
    "KeyU",
    "KeyV",
    "KeyW",
    "KeyX",
    "KeyY",
    "KeyZ",
    "Digit1",
    "Digit2",
    "Digit3",
    "Digit4",
    "Digit5",
    "Digit6",
    "Digit7",
    "Digit8",
    "Digit9",
    "Digit0",
    "F1",
    "F2",
    "F3",
    "F4",
    "F5",
    "F6",
    "F7",
    "F8",
    "F9",
    "F10",
    "F11",
    "F12",
    "F13",
    "F14",
    "F15",
    "F16",
    "F17",
    "F18",
    "F19",
    "F20",
    "F21",
    "F22",
    "F23",
    "F24",
    "ControlLeft",
    "ControlRight",
    "AltLeft",
    "AltRight",
    "ShiftLeft",
    "ShiftRight",
    "MetaLeft",
    "MetaRight",
    "Backspace",
    "Tab",
    "Enter",
    "CapsLock",
    "Escape",
    "Space",
    "PageUp",
    "PageDown",
    "End",
    "Home",
    "ArrowLeft",
    "ArrowUp",
    "ArrowRight",
    "ArrowDown",
    "Insert",
    "Delete",
    "Semicolon",
    "Equal",
    "Comma",
    "Minus",
    "Period",
    "Slash",
    "Backquote",
    "BracketLeft",
    "Backslash",
    "BracketRight",
    "Quote",
    "IntlBackslash",
    "IntlRo",
    "Numpad0",
    "Numpad1",
    "Numpad2",
    "Numpad3",
    "Numpad4",
    "Numpad5",
    "Numpad6",
    "Numpad7",
    "Numpad8",
    "Numpad9",
    "NumpadMultiply",
    "NumpadAdd",
    "NumpadSubtract",
    "NumpadDecimal",
    "NumpadDivide",
    "NumpadEnter",
    "NumLock",
    "ScrollLock",
    "Pause",
    "PrintScreen",
    "ContextMenu",
];

#[cfg(test)]
mod tests;
