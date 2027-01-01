use std::collections::HashSet;

use serde_json::json;
use veyvox_call::quality::ScreenChoice;

use super::*;
use crate::keys::KeyAction;

const VOICE: &str = "veyvox-voice-settings";

fn server() -> Origin {
    "https://example.com".parse().unwrap()
}

/// As a store of the client before this one wrote it down.
fn store(state: &Value) -> String {
    json!({ "state": state, "version": 0 }).to_string()
}

fn adopt_from(pages: &[(&str, String)], device: Device) -> BTreeMap<String, String> {
    let pages = pages.iter().cloned();
    let pages = pages.map(|(name, text)| (name.to_owned(), text)).collect();
    let adopted = adopt(&server(), &pages, Some("de".to_owned()), device);
    adopted.texts.into_iter().collect()
}

fn read<T: DeserializeOwned>(texts: &BTreeMap<String, String>, name: &str) -> T {
    serde_json::from_str(&texts[name]).unwrap()
}

#[test]
fn games_find_what_they_kept() {
    let texts = adopt_from(
        &[
            ("veyvox-game-pref:juno:sound:music", "0.5".to_owned()),
            ("veyvox-game-pref:juno:theme", "dark".to_owned()),
            ("veyvox-game-pref:jolf:ball", "red".to_owned()),
        ],
        Device::Same,
    );

    let juno: BTreeMap<String, String> = read(&texts, "adopted-game-juno");
    let expected = [("sound:music", "0.5"), ("theme", "dark")];
    assert_eq!(
        juno,
        expected
            .map(|(name, it)| (name.to_owned(), it.to_owned()))
            .into()
    );
    assert_eq!(texts["adopted-game-jolf"], r#"{"ball":"red"}"#);
}

#[test]
fn what_somebody_chose_is_there_again() {
    let layout =
        json!({ "leftPanelWidth": 300, "rightPanelWidth": 260.4, "memberListOpen": false });
    let texts = adopt_from(
        &[
            ("veyvox-language", "pt".to_owned()),
            ("veyvox-theme", store(&json!({ "preference": "light" }))),
            ("veyvox-interface-scale", store(&json!({ "scale": 125 }))),
            ("veyvox-ui-settings", store(&layout)),
            ("veyvox_notifications", "0".to_owned()),
            (VOICE, store(&json!({ "messageSoundAllChannels": true }))),
        ],
        Device::Same,
    );

    let expected = Settings {
        server: Some("https://example.com".to_owned()),
        language: Some("pt".to_owned()),
        theme: Theme::Light,
        left_width: Some(300),
        right_width: Some(260),
        is_right_closed: true,
        scale: 125.into(),
        without_notices: true,
        every_message_sounds: true,
        keybinds: Vec::new(),
        accepted_terms: BTreeMap::new(),
        without_reports: std::collections::BTreeSet::new(),
    };
    assert_eq!(read::<Settings>(&texts, settings::NAME), expected);
}

#[test]
fn what_was_left_to_the_device_stays_so() {
    let texts = adopt_from(
        &[
            ("veyvox-language", "auto".to_owned()),
            ("veyvox-theme", store(&json!({ "preference": "auto" }))),
            ("veyvox_token", String::new()),
        ],
        Device::Same,
    );

    let expected = Settings {
        server: Some("https://example.com".to_owned()),
        ..Settings::default()
    };
    assert_eq!(read::<Settings>(&texts, settings::NAME), expected);
    // There is nothing to take over for calls.
    assert_eq!(texts.len(), 1);
}

#[test]
fn the_language_from_outside_of_the_pages_counts_if_they_have_none() {
    let texts = adopt_from(&[], Device::Other);

    let settings: Settings = read(&texts, settings::NAME);
    assert_eq!(settings.language.as_deref(), Some("de"));
}

#[test]
fn calls_sound_and_look_as_before() {
    let voice = json!({
        "isMuted": true,
        "inputDeviceId": "a", "outputDeviceId": null, "cameraDeviceId": "c",
        "inputVolume": 80, "rnnoiseEnabled": false,
        "voiceGateEnabled": true, "voiceGateThresholdDb": -42.5,
        "cameraConfig": { "height": 1080, "fps": 30, "customBitrateKbps": null },
        "screenShareConfig": { "height": "native", "fps": 30, "mode": "text", "codec": "vp9" },
        "receiveVideoMode": "saver",
        "voiceLayout": "stage-side", "pipEnabled": false,
        "ownViewHidden": { "tile": true, "screen": false }, "ownViewRemembered": true,
        "participantVolumes": { "7": 150, "8": 100, "9": 20, "x": 5 },
        "participantMutes": { "9": true, "8": false },
    });
    let texts = adopt_from(&[(VOICE, store(&voice))], Device::Same);

    let calls: CallSettings = read(&texts, CALLS);
    assert_eq!(calls.microphone.as_deref(), Some("a"));
    assert_eq!(calls.speakers, None);
    assert_eq!((calls.input_volume, calls.output_volume), (80, 100));
    assert!(calls.noise_suppression && calls.echo_cancellation && calls.gate);
    assert!((calls.gate_threshold_db + 42.5).abs() < f32::EPSILON);
    assert_eq!(calls.camera_quality.height, 1080);
    // The app decides about a share now.
    assert_eq!(calls.screen, ScreenChoice::default());
    let expected = [(UserId::new(7), 150), (UserId::new(9), 0)];
    assert_eq!(calls.volumes, BTreeMap::from(expected));

    let view: Choices = read(&texts, CALL_VIEW);
    assert!(view.is_muted && !view.is_deafened && !view.floats);
    assert!(view.own_view.hides_tile && !view.own_view.hides_screen);
}

#[test]
fn another_program_has_other_names_for_microphones() {
    let voice = store(&json!({ "inputDeviceId": "a" }));

    let texts = adopt_from(&[(VOICE, voice)], Device::Other);

    assert_eq!(read::<CallSettings>(&texts, CALLS), CallSettings::default());
}

#[test]
fn drafts_go_to_the_account_that_wrote_them() {
    let states = json!({ "states": [
        [json!(["https://example.com", "1", "5"]).to_string(), { "draftText": "hi" }],
        [json!(["https://example.com", "2", "5"]).to_string(), { "draftText": "hello" }],
        [json!(["https://example.com", "2", "6"]).to_string(), { "draftText": "  " }],
        [json!(["https://example.org", "1", "5"]).to_string(), { "draftText": "elsewhere" }],
        ["no name", { "draftText": "lost" }],
    ] });

    let texts = adopt_from(&[("composerStore@v1", store(&states))], Device::Same);

    let drafts: Vec<_> = texts
        .iter()
        .filter(|(name, _)| name.starts_with("drafts-"))
        .collect();
    assert_eq!(drafts.len(), 2);
    assert!(drafts[0].1.contains("hi") && drafts[1].1.contains("hello"));
}

#[test]
fn keys_get_their_names_back() {
    let state = json!({ "keybinds": [
        { "actionId": "toggleMute", "keys": [hash("KeyM"), hash("ControlLeft")], "displayLabel": "Ctrl + M" },
        { "actionId": "pushToTalk", "keys": [], "mouseButton": 4, "displayLabel": "Mouse 4" },
        { "actionId": "disconnect", "keys": [1, hash("KeyM")], "displayLabel": "?" },
        { "actionId": "toggleCamera", "keys": [], "displayLabel": "nothing" },
        { "actionId": "toggleCamera", "keys": [], "mouseButton": 1, "displayLabel": "left" },
        { "actionId": "somethingNew", "keys": [hash("KeyM")], "displayLabel": "M" },
        "no keybind",
    ] });

    let read = keybinds(&state);

    assert_eq!(read.len(), 2);
    assert_eq!(read[0].keys, ["ControlLeft", "KeyM"]);
    assert_eq!(
        (read[1].action, read[1].button),
        (KeyAction::PushToTalk, Some(4))
    );
}

/// Numbers that the web client itself made.
#[test]
fn a_number_is_made_as_the_web_client_made_it() {
    assert_eq!(hash("KeyA"), 2_089_282_927);
    assert_eq!(hash("ControlLeft"), 12_096_465);
}

#[test]
fn no_two_keys_have_the_same_number() {
    let numbers: HashSet<u32> = CODES.iter().map(|code| hash(code)).collect();

    assert_eq!(numbers.len(), CODES.len());
}
