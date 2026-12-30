//! What a record may say. Reports come from anybody, and the log is read by people who
//! ask others for help, so nothing gets in that is not one of the words here: no
//! message, name, address, id or search term.

use std::ops::RangeInclusive;

use serde::Serialize;
use serde_json::Value;
use veyvox_protocol::ErrorCode;

const CLIENT_EVENTS: &[&str] = &[
    "runtime-error",
    "unhandled-rejection",
    "console-error",
    "console-warning",
    "api-failed",
    "ws-error",
    "ws-closed",
    "ws-reconnect",
    "voice-state",
    "voice-connect-failed",
    "voice-device-failed",
    "voice-track-failed",
    "voice-data-invalid",
    "desktop-recovery",
    "desktop-update",
    "desktop-keybind",
];
const SUBSYSTEMS: &[&str] = &[
    "app",
    "api",
    "websocket",
    "voice",
    "desktop",
    "server",
    "security",
];
const LEVELS: &[&str] = &["info", "warning", "error"];
const CLIENTS: &[&str] = &["web", "desktop", "android"];
const SYSTEMS: &[&str] = &[
    "windows-x86_64",
    "windows-aarch64",
    "linux-x86_64",
    "linux-aarch64",
    "macos-x86_64",
    "macos-aarch64",
    "android-x86_64",
    "android-aarch64",
];
const ERROR_NAMES: &[&str] = &[
    "Error",
    "TypeError",
    "RangeError",
    "ReferenceError",
    "SyntaxError",
    "URIError",
    "EvalError",
    "AggregateError",
    "AbortError",
    "TimeoutError",
    "NetworkError",
    "NotAllowedError",
    "NotFoundError",
    "NotReadableError",
    "NotSupportedError",
    "SecurityError",
    "InvalidStateError",
    "OverconstrainedError",
    "OperationError",
    "ConnectionError",
    "TrackInvalidError",
    "MediaDeviceFailure",
    "DeviceUnsupportedError",
    "NegotiationError",
    "PublishTrackError",
    "PublishDataError",
    "SignalRequestError",
    "SignalReconnectError",
    "UnexpectedConnectionState",
    "UnsupportedServer",
];
const NETWORK_CODES: &[&str] = &[
    "ECONNREFUSED",
    "ECONNRESET",
    "ETIMEDOUT",
    "ENOTFOUND",
    "EAI_AGAIN",
    "EADDRINUSE",
    "EADDRNOTAVAIL",
    "ENOENT",
    "ENOSPC",
    "EACCES",
    "EPERM",
    "EPIPE",
    "ERR_NETWORK",
    "ERR_CONNECTION_CLOSED",
    "ERR_INTERNET_DISCONNECTED",
];
const STATES: &[&str] = &[
    "connecting",
    "connected",
    "reconnecting",
    "signalReconnecting",
    "disconnected",
    "load-failed",
    "render-gone",
    "unresponsive",
    "renderer-stalled",
    "failed",
    "error",
    "ready",
    "checking",
    "idle",
    "normal",
    "recovery",
    "available",
    "downloading",
    "up-to-date",
    "available-manual",
    "downloaded",
    "external",
];
const METHODS: &[&str] = &["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];
const DIRECTIVES: &[&str] = &[
    "default-src",
    "script-src",
    "script-src-elem",
    "script-src-attr",
    "style-src",
    "style-src-elem",
    "style-src-attr",
    "img-src",
    "font-src",
    "connect-src",
    "media-src",
    "object-src",
    "frame-src",
    "frame-ancestors",
    "worker-src",
    "base-uri",
    "form-action",
];
/// Parts of paths that are the same for everybody. Anything else could be an id, an
/// invite or the name of a file.
const ROUTE_PARTS: &[&str] = &[
    "",
    "api",
    "auth",
    "login",
    "register",
    "users",
    "@me",
    "spaces",
    "channels",
    "messages",
    "dm",
    "pins",
    "reactions",
    "members",
    "roles",
    "settings",
    "admin",
    "instance",
    "info",
    "health",
    "files",
    "uploads",
    "livekit",
    "token",
    "soundboard",
    "play",
    "social",
    "friends",
    "requests",
    "search",
    "stickers",
    "sticker-store",
    "packs",
    "sticker-packs",
    "join-requests",
    "request-join",
    "join",
    "invites",
    "bots",
    "webhooks",
    "diagnostics",
    "updates",
    "verify-password",
    "change-password",
    "ack",
    "approve",
    "around",
    "assets",
    "available",
    "bans",
    "bookmarks",
    "categories",
    "channel-layout",
    "check-invite",
    "check-username",
    "cleanup",
    "cleanup-media",
    "cleanup-tus",
    "collect",
    "commands",
    "config",
    "cover",
    "created",
    "csp-report",
    "discover",
    "disk",
    "enabled",
    "failures",
    "from-favorite",
    "game-icons",
    "games",
    "gif",
    "github",
    "group",
    "icon",
    "install",
    "interactions",
    "items",
    "keys",
    "metadata",
    "mutuals",
    "my-packs",
    "new-version",
    "notification-settings",
    "order",
    "orphans",
    "overrides",
    "preview",
    "private-sticker-packs",
    "push",
    "ranking",
    "realtime",
    "redemptions",
    "reinstate",
    "reject",
    "reset-password",
    "respond",
    "reviews",
    "revoke",
    "role",
    "rollback",
    "rooms",
    "rotate",
    "sidebar-dms",
    "slack",
    "space-invite",
    "space-layout",
    "stats",
    "status",
    "sticker-library",
    "sticker-pack",
    "storage",
    "streaming",
    "submit",
    "subscriptions",
    "sweep",
    "sync",
    "terms",
    "tokens",
    "transfer",
    "transfer-ownership",
    "trending",
    "update",
    "update-status",
    "viewers",
];
const MAX_ROUTE_PARTS: usize = 17;
const MAX_FRAMES: usize = 8;

const LAST_TIME: i64 = 8_640_000_000_000_000;
const MAX_COUNT: i64 = 10_000;
const MAX_STATUS: i64 = 599;
const MAX_REASON: i64 = 65_535;
const DAY_MS: i64 = 86_400_000;

/// Something that happened. Only known words and numbers within reason are ever in it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    #[serde(rename = "event")]
    kind: &'static str,
    subsystem: &'static str,
    level: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    desktop_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    client: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    system: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    attempt: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    duration_ms: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    method: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    route: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    state: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    directive: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error_name: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error_code: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    frames: Vec<String>,
}

/// How bad it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(missing_docs, reason = "the names say it")]
pub enum Level {
    Info,
    Warning,
    Error,
}

impl Level {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }
}

impl Event {
    /// What a client reports, without whatever does not belong in it. `None` if it is
    /// no report, or one only the server makes.
    pub fn reported(sent: &Value) -> Option<Self> {
        let text = |name: &str| sent.get(name).and_then(Value::as_str);
        let word = |name, words| text(name).and_then(|text| known(text, words));
        let number = |name: &str, range: RangeInclusive<i64>| {
            sent.get(name)
                .and_then(Value::as_i64)
                .filter(|number| range.contains(number))
        };
        let version = |name| {
            text(name)
                .filter(|text| is_version(text))
                .map(str::to_owned)
        };

        Some(Self {
            kind: word("event", CLIENT_EVENTS)?,
            subsystem: word("subsystem", SUBSYSTEMS)?,
            level: word("level", LEVELS)?,
            version: version("version"),
            desktop_version: version("desktopVersion"),
            client: word("client", CLIENTS),
            system: word("system", SYSTEMS),
            at: number("at", 0..=LAST_TIME),
            count: number("count", 0..=MAX_COUNT),
            status: number("status", 0..=MAX_STATUS),
            reason: number("reason", 0..=MAX_REASON),
            attempt: number("attempt", 0..=MAX_COUNT),
            duration_ms: number("durationMs", 0..=DAY_MS),
            method: word("method", METHODS),
            route: text("route").and_then(route),
            state: word("state", STATES),
            directive: word("directive", DIRECTIVES),
            error_name: word("errorName", ERROR_NAMES),
            error_code: text("errorCode")
                .filter(|code| is_error_code(code))
                .map(str::to_owned),
            frames: sent
                .get("frames")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .take(MAX_FRAMES)
                .filter_map(Value::as_str)
                .filter(|frame| is_frame(frame))
                .map(str::to_owned)
                .collect(),
        })
    }

    fn of_server(kind: &'static str, level: Level) -> Self {
        Self {
            kind,
            subsystem: "server",
            level: level.as_str(),
            ..Self::default()
        }
    }

    /// The server started, with this version.
    #[must_use]
    pub fn started(version: &str) -> Self {
        Self {
            version: Some(version.to_owned()),
            ..Self::of_server("server-started", Level::Info)
        }
    }

    /// The server stopped, as it was asked to.
    #[must_use]
    pub fn stopped() -> Self {
        Self::of_server("server-stopped", Level::Info)
    }

    /// The server logged something in this place of its code. What it logged may be
    /// about somebody, so only the place is kept.
    #[must_use]
    pub fn logged(level: Level, file: Option<&str>, line: Option<u32>) -> Self {
        // The rest of the path is about the computer the server was built on.
        let name = file.and_then(|file| file.rsplit(['/', '\\']).next());
        Self {
            frames: name
                .map(|name| format!("{name}:{}", line.unwrap_or_default()))
                .into_iter()
                .collect(),
            ..Self::of_server("server-log", level)
        }
    }

    /// The server answered a request badly, or late.
    #[must_use]
    pub fn answered(method: &str, route: &str, status: u16, duration_ms: i64) -> Self {
        let level = if status >= 500 {
            Level::Error
        } else {
            Level::Warning
        };
        Self {
            method: known(method, METHODS),
            route: Some(route.to_owned()),
            status: Some(status.into()),
            duration_ms: Some(duration_ms.min(DAY_MS)),
            ..Self::of_server("server-log", level)
        }
    }

    /// A browser refused to load something because of the policy of the web client.
    #[must_use]
    pub fn violated(directive: Option<&str>) -> Self {
        let directive = directive.and_then(|directive| directive.split(' ').next());
        Self {
            kind: "csp-violation",
            subsystem: "security",
            level: Level::Warning.as_str(),
            directive: directive.and_then(|directive| known(directive, DIRECTIVES)),
            ..Self::default()
        }
    }
}

fn known(text: &str, words: &'static [&'static str]) -> Option<&'static str> {
    words.iter().copied().find(|word| *word == text)
}

/// A path with nothing in it but what is the same for everybody.
fn route(path: &str) -> Option<String> {
    if !path.starts_with('/') || path.starts_with("//") {
        return None;
    }

    let path = path.split(['?', '#']).next()?;
    let parts: Vec<_> = path
        .split('/')
        .take(MAX_ROUTE_PARTS)
        .map(|part| known(part, ROUTE_PARTS).unwrap_or(":id"))
        .collect();
    Some(parts.join("/"))
}

fn is_error_code(code: &str) -> bool {
    let is_react = code
        .strip_prefix("REACT_")
        .is_some_and(|number| is_number(number, 4));
    is_react
        || NETWORK_CODES.contains(&code)
        || ErrorCode::ALL.iter().any(|known| known.as_str() == code)
}

fn is_number(text: &str, max_length: usize) -> bool {
    (1..=max_length).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// `1.2.3`, or `1.2.3-beta.1`.
fn is_version(text: &str) -> bool {
    let (numbers, label) = match text.split_once('-') {
        Some((numbers, label)) => (numbers, Some(label)),
        None => (text, None),
    };
    let numbers: Vec<_> = numbers.split('.').collect();
    let is_label = |label: &str| {
        (1..=32).contains(&label.len())
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-'))
    };
    numbers.len() == 3
        && numbers.iter().all(|number| is_number(number, 6))
        && label.is_none_or(is_label)
}

/// A place in the source code of the client: `app.rs:12:34`.
/// `app.rs:12:3`, or `app.rs:12`.
fn is_frame(text: &str) -> bool {
    let mut parts = text.splitn(3, ':');
    let (Some(file), Some(line), column) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let Some((name, extension)) = file.rsplit_once('.') else {
        return false;
    };

    is_number(line, 8)
        && column.is_none_or(|column| is_number(column, 8))
        && matches!(extension, "rs" | "js" | "cjs" | "mjs" | "ts" | "tsx")
        && (1..=100).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use serde_json::json;

    use super::*;

    /// A report with everything it can have.
    fn report() -> Value {
        json!({
            "event": "api-failed", "subsystem": "api", "level": "error", "version": "1.2.3",
            "desktopVersion": "1.2.3-beta.1", "client": "desktop", "at": 1, "count": 2, "status": 500,
            "reason": 1006, "attempt": 3, "durationMs": 4, "method": "GET", "route": "/api/spaces/:id",
            "state": "failed", "directive": "img-src", "errorName": "TypeError",
            "errorCode": "ECONNRESET", "frames": ["index-a1.js:1:2", "app.rs:12:3"],
        })
    }

    #[test]
    fn a_report_is_kept_as_it_is() {
        let event = Event::reported(&report()).unwrap();

        assert_eq!(serde_json::to_value(event).unwrap(), report());
    }

    #[test]
    fn what_could_be_about_somebody_is_left_out() {
        let mut sent = report();
        for (name, value) in [
            ("version", json!("alice")),
            ("desktopVersion", json!("1.2")),
            ("client", json!("alice's phone")),
            ("at", json!(-1)),
            ("count", json!(10_001)),
            ("status", json!("500")),
            ("reason", json!(0.5)),
            ("attempt", json!(null)),
            ("durationMs", json!(86_400_001)),
            ("method", json!("STEAL")),
            ("state", json!("at home")),
            ("directive", json!("https://example.com")),
            ("errorName", json!("AliceError")),
            ("errorCode", json!("REACT_12345")),
            ("frames", json!(["C:/alice/index.js:1:2", "alice", 7])),
            ("message", json!("a secret")),
        ] {
            sent[name] = value;
        }

        let event = Event::reported(&sent).unwrap();

        assert_eq!(
            serde_json::to_value(event).unwrap(),
            json!({ "event": "api-failed", "subsystem": "api", "level": "error", "route": "/api/spaces/:id" })
        );
    }

    #[rstest]
    #[case(
        "/api/channels/123/messages?q=secret",
        Some("/api/channels/:id/messages")
    )]
    #[case("/register#invite", Some("/register"))]
    #[case("//example.com/api", None)]
    #[case("https://example.com/api", None)]
    fn a_route_has_no_ids(#[case] path: &str, #[case] expected: Option<&str>) {
        assert_eq!(route(path).as_deref(), expected);
    }

    #[test]
    fn a_long_route_is_cut() {
        assert_eq!(route(&"/api".repeat(50)).unwrap(), "/api".repeat(16));
    }

    #[rstest]
    #[case::of_nothing(json!({}))]
    #[case::no_object(json!([1]))]
    #[case::unknown(json!({ "event": "hello", "subsystem": "app", "level": "info" }))]
    #[case::of_the_server(json!({ "event": "server-started", "subsystem": "server", "level": "info" }))]
    #[case::of_a_browser(json!({ "event": "csp-violation", "subsystem": "security", "level": "info" }))]
    fn what_is_no_report_of_a_client_is_refused(#[case] sent: Value) {
        assert_eq!(Event::reported(&sent), None);
    }

    #[rstest]
    #[case("ECONNRESET")]
    #[case("REACT_418")]
    #[case("rate_limited")]
    fn codes_everybody_can_look_up_are_kept(#[case] code: &str) {
        assert!(is_error_code(code));
    }

    #[test]
    fn a_place_in_the_code_says_nothing_about_the_computer_it_was_built_on() {
        let event = Event::logged(Level::Error, Some("/home/alice/src/main.rs"), Some(12));

        assert_eq!(event.frames, ["main.rs:12"]);
    }
}
