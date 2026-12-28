//! What a game says about itself.
//!
//! A manifest comes from somebody else, so nothing of it is used before it was looked
//! at here. The texts of the errors are for admins, and for authors of games.

use std::{cmp::Ordering, collections::BTreeSet, path::Path};

use base64::{Engine as _, prelude::BASE64_STANDARD};
use ring::signature::{ED25519, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use url::Url;

/// The largest package of a game, in bytes, packed and unpacked.
pub(super) const MAX_BUNDLE: u64 = 104_857_600;
/// Versions of the interface between games and the server that this server has. With
/// version 2 the server part can be a WebAssembly module.
const API_VERSIONS: [u64; 2] = [1, 2];
const MODULE_API_VERSION: u64 = 2;
/// Numbers that JavaScript has exactly.
const MAX_NUMBER: u64 = (1 << 53) - 1;
const MAX_PATH: usize = 256;

/// What a game may do. Its manifest asks for it, and it does not get installed
/// without.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Permission {
    /// Ask who is in the call.
    #[serde(rename = "voice.presence")]
    VoicePresence,
    /// Read names and pictures.
    #[serde(rename = "profiles.read")]
    ProfilesRead,
    /// Read the ranking.
    #[serde(rename = "ranking.read")]
    RankingRead,
    /// Write results of rounds.
    #[serde(rename = "ranking.write")]
    RankingWrite,
    /// Let the clients of players send each other messages in real time.
    #[serde(rename = "realtime.data")]
    RealtimeData,
}

/// What a game can do without. It is off until an admin allows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum OptionalPermission {
    /// Connect players directly, which lets them see each other's IP address.
    #[serde(rename = "realtime.direct")]
    RealtimeDirect,
}

impl Permission {
    /// What a game stands for that does not say what it needs: everything there was
    /// when games could not say so. Nothing is ever added here.
    pub(super) const LEGACY: [Self; 4] = [
        Self::VoicePresence,
        Self::ProfilesRead,
        Self::RankingRead,
        Self::RankingWrite,
    ];
}

/// What a game offers besides playing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Capabilities {
    /// It has a ranking.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ranking: Option<bool>,
    /// It has players that are no people.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bots: Option<bool>,
}

/// A manifest that was checked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Manifest {
    schema_version: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    api_version: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    permissions: Option<BTreeSet<Permission>>,
    /// `None` if it does not say what it can do without.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub optional_permissions: Option<BTreeSet<OptionalPermission>>,
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub license: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    pub min_players: u64,
    pub max_players: u64,
    pub capabilities: Capabilities,
    pub bundle: Bundle,
    pub entry: Entry,
    #[serde(skip_serializing_if = "Option::is_none")]
    signature: Option<Signature>,
}

/// Where the package of a game is, and how to know that it is the right one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Bundle {
    pub url: String,
    pub sha256: String,
    pub size_bytes: u64,
}

/// Files in the package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct Entry {
    pub server: String,
    pub client: String,
    pub icon: String,
    pub cover: String,
    /// The rules of a real-time game, a module that `veyvox-play` calculates.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub simulation: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Signature {
    public_key: String,
    value: String,
}

/// What is wrong with a manifest.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub(super) struct BadManifest(String);

type Checked<T> = Result<T, BadManifest>;

fn bad<T>(what: impl Into<String>) -> Checked<T> {
    Err(BadManifest(what.into()))
}

impl Manifest {
    /// Reads a manifest and checks all of it, its signature too.
    pub(super) fn parse(text: &[u8]) -> Checked<Self> {
        let Ok(value) = serde_json::from_slice::<Value>(text) else {
            return bad("the manifest is no JSON");
        };
        let manifest = Self::read(&value)?;
        manifest.signing_key()?;
        Ok(manifest)
    }

    fn read(value: &Value) -> Checked<Self> {
        let Value::Object(fields) = value else {
            return bad("the manifest must be an object");
        };
        if fields.get("schemaVersion").and_then(Value::as_u64) != Some(1) {
            return bad("schemaVersion must be 1");
        }

        let api_version = api_version(fields)?;
        let permissions = permissions(fields)?;
        let manifest = Self {
            schema_version: 1,
            api_version,
            optional_permissions: optional_permissions(fields)?,
            permissions,
            id: game_id(fields)?,
            name: text(fields, "name", 64)?,
            version: version(fields)?,
            description: text(fields, "description", 500)?,
            author: text(fields, "author", 100)?,
            license: text(fields, "license", 64)?,
            homepage: fields
                .contains_key("homepage")
                .then(|| address(fields, "homepage"))
                .transpose()?,
            min_players: number(fields, "minPlayers", 1, MAX_NUMBER)?,
            max_players: number(fields, "maxPlayers", 1, MAX_NUMBER)?,
            capabilities: capabilities(fields)?,
            bundle: bundle(fields)?,
            entry: entry(fields)?,
            signature: signature(fields)?,
        };

        if manifest.max_players < manifest.min_players {
            return bad("maxPlayers must not be less than minPlayers");
        }
        if ServerPart::of(&manifest.entry.server) == Some(ServerPart::Module)
            && api_version != Some(MODULE_API_VERSION)
        {
            return bad("a server entry that is a .wasm module needs apiVersion 2");
        }
        if let Some(simulation) = &manifest.entry.simulation {
            if ServerPart::of(simulation) != Some(ServerPart::Module) {
                return bad("entry.simulation must be a .wasm module");
            }
            if api_version != Some(MODULE_API_VERSION)
                || !manifest.permissions().contains(&Permission::RealtimeData)
            {
                return bad("entry.simulation needs apiVersion 2 and the permission realtime.data");
            }
        }
        if manifest
            .optional_permissions
            .as_ref()
            .is_some_and(|asked| asked.contains(&OptionalPermission::RealtimeDirect))
            && !manifest.permissions().contains(&Permission::RealtimeData)
        {
            return bad("realtime.direct needs the permission realtime.data");
        }
        Ok(manifest)
    }

    /// What it needs.
    pub(super) fn permissions(&self) -> BTreeSet<Permission> {
        self.permissions
            .clone()
            .unwrap_or_else(|| Permission::LEGACY.into())
    }

    /// The key it is signed with, in base64, or `None` if it is not signed.
    pub(super) fn signing_key(&self) -> Checked<Option<String>> {
        /// What comes before an Ed25519 key in the form that keys are exchanged in.
        const PREFIX: [u8; 12] = [
            0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
        ];
        const KEY: usize = 32;

        let Some(signature) = &self.signature else {
            return Ok(None);
        };
        let decode = |text: &str| BASE64_STANDARD.decode(text.trim()).ok();
        let Some(whole) = decode(&signature.public_key) else {
            return bad("signature.publicKey is no public key");
        };
        let Some(key) = whole.strip_prefix(&PREFIX).filter(|key| key.len() == KEY) else {
            return bad("signature.publicKey must be an Ed25519 key");
        };

        let signed = format!("{}\n{}\n{}", self.id, self.version, self.bundle.sha256);
        let value = decode(&signature.value).unwrap_or_default();
        if UnparsedPublicKey::new(&ED25519, key)
            .verify(signed.as_bytes(), &value)
            .is_err()
        {
            return bad("the signature does not match");
        }
        Ok(Some(BASE64_STANDARD.encode(whole)))
    }
}

/// Whether this can be the id of a game. It is also the name of a directory.
pub(super) fn is_game_id(id: &str) -> bool {
    (2..=32).contains(&id.len())
        && !id.starts_with('-')
        && id
            .bytes()
            .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-'))
}

/// How the server part of a game is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ServerPart {
    /// JavaScript, which needs an engine.
    Script,
    /// A module of its own.
    Module,
}

impl ServerPart {
    pub fn of(path: &str) -> Option<Self> {
        match Path::new(path).extension()?.to_str()? {
            "js" | "mjs" => Some(Self::Script),
            "wasm" => Some(Self::Module),
            _ => None,
        }
    }
}

/// The parts of a path within a package, or `None` if it could lead out of it on any
/// system.
pub(super) fn parts_of(path: &str) -> Option<Vec<&str>> {
    let is_safe = |part: &&str| {
        !part.is_empty() && *part != "." && *part != ".." && !part.contains(['\\', ':', '\0'])
    };
    let parts: Vec<_> = path.split('/').collect();
    parts.iter().all(is_safe).then_some(parts)
}

fn game_id(fields: &Map<String, Value>) -> Checked<String> {
    match fields.get("id") {
        Some(Value::String(id)) if is_game_id(id) => Ok(id.clone()),
        _ => bad("id must have 2 to 32 characters: a-z, 0-9 and -, not first"),
    }
}

fn version(fields: &Map<String, Value>) -> Checked<String> {
    match fields.get("version") {
        Some(Value::String(version)) if Version::parse(version).is_some() => Ok(version.clone()),
        _ => bad("version must be a version such as 1.2.3 (SemVer)"),
    }
}

fn api_version(fields: &Map<String, Value>) -> Checked<Option<u64>> {
    match fields.get("apiVersion") {
        None => Ok(None),
        Some(value) => match value.as_u64().filter(|one| API_VERSIONS.contains(one)) {
            Some(version) => Ok(Some(version)),
            None => bad("this server does not have that apiVersion (it has 1 and 2)"),
        },
    }
}

fn permissions(fields: &Map<String, Value>) -> Checked<Option<BTreeSet<Permission>>> {
    let Some(asked) = names(fields, "permissions")? else {
        return Ok(None);
    };

    asked
        .into_iter()
        .map(|name| {
            let known = serde_json::from_value(Value::from(name));
            known.or_else(|_| {
                let shown: String = name.chars().take(64).collect();
                bad(format!(
                    "permissions has one this server does not know: {shown}"
                ))
            })
        })
        .collect::<Checked<_>>()
        .map(Some)
}

/// One that is not known is left out: the game can do without.
fn optional_permissions(
    fields: &Map<String, Value>,
) -> Checked<Option<BTreeSet<OptionalPermission>>> {
    let asked = names(fields, "optionalPermissions")?;
    Ok(asked.map(|names| {
        names
            .into_iter()
            .filter_map(|name| serde_json::from_value(Value::from(name)).ok())
            .collect()
    }))
}

fn names<'a>(fields: &'a Map<String, Value>, name: &str) -> Checked<Option<Vec<&'a str>>> {
    let Some(value) = fields.get(name) else {
        return Ok(None);
    };
    value
        .as_array()
        .and_then(|values| values.iter().map(Value::as_str).collect::<Option<Vec<_>>>())
        .map_or_else(
            || bad(format!("{name} must be a list of names")),
            |names| Ok(Some(names)),
        )
}

fn capabilities(fields: &Map<String, Value>) -> Checked<Capabilities> {
    match fields.get("capabilities") {
        None => Ok(Capabilities::default()),
        Some(value) if value.is_object() => Capabilities::deserialize(value)
            .or_else(|_| bad("capabilities.ranking and capabilities.bots must be true or false")),
        Some(_) => bad("capabilities must be an object"),
    }
}

fn bundle(fields: &Map<String, Value>) -> Checked<Bundle> {
    let Some(Value::Object(bundle)) = fields.get("bundle") else {
        return bad("bundle must be an object");
    };
    let sha256 = bundle
        .get("sha256")
        .and_then(Value::as_str)
        .filter(|hash| hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()));
    let Some(sha256) = sha256 else {
        return bad("bundle.sha256 must have 64 hexadecimal digits");
    };

    Ok(Bundle {
        url: address(bundle, "url")
            .or_else(|_| bad("bundle.url must be an http or https address"))?,
        sha256: sha256.to_ascii_lowercase(),
        size_bytes: number(bundle, "sizeBytes", 1, MAX_BUNDLE)?,
    })
}

fn entry(fields: &Map<String, Value>) -> Checked<Entry> {
    let Some(Value::Object(entry)) = fields.get("entry") else {
        return bad("entry must be an object");
    };
    let path = |name: &str| {
        entry
            .get(name)
            .and_then(Value::as_str)
            .filter(|path| path.len() <= MAX_PATH && parts_of(path).is_some())
            .map_or_else(
                || bad(format!("entry.{name} must be a path within the package")),
                |path| Ok(path.to_owned()),
            )
    };
    Ok(Entry {
        server: path("server")?,
        client: path("client")?,
        icon: path("icon")?,
        cover: path("cover")?,
        simulation: entry
            .contains_key("simulation")
            .then(|| path("simulation"))
            .transpose()?,
    })
}

fn signature(fields: &Map<String, Value>) -> Checked<Option<Signature>> {
    match fields.get("signature") {
        None => Ok(None),
        Some(Value::Object(signature)) => Ok(Some(Signature {
            public_key: text(signature, "publicKey", 256)?,
            value: text(signature, "value", 256)?,
        })),
        Some(_) => bad("signature must be an object"),
    }
}

fn text(fields: &Map<String, Value>, name: &str, most: usize) -> Checked<String> {
    fields
        .get(name)
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty() && text.chars().count() <= most)
        .map_or_else(
            || {
                bad(format!(
                    "{name} must be a text of at most {most} characters"
                ))
            },
            |text| Ok(text.trim().to_owned()),
        )
}

fn number(fields: &Map<String, Value>, name: &str, least: u64, most: u64) -> Checked<u64> {
    fields
        .get(name)
        .and_then(Value::as_u64)
        .filter(|number| (least..=most).contains(number))
        .map_or_else(
            || {
                bad(format!(
                    "{name} must be a whole number from {least} to {most}"
                ))
            },
            Ok,
        )
}

fn address(fields: &Map<String, Value>, name: &str) -> Checked<String> {
    fields
        .get(name)
        .and_then(Value::as_str)
        .filter(|address| is_web_address(address))
        .map_or_else(
            || bad(format!("{name} must be an http or https address")),
            |address| Ok(address.to_owned()),
        )
}

pub(super) fn is_web_address(address: &str) -> bool {
    Url::parse(address).is_ok_and(|url| matches!(url.scheme(), "http" | "https"))
}

/// A version of a game, which can be compared (`SemVer` 2.0.0). What comes after a `+`
/// does not count.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Version {
    numbers: [u64; 3],
    before_release: Vec<Label>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Label {
    Number(u64),
    Text(String),
}

impl Version {
    pub(super) fn parse(text: &str) -> Option<Self> {
        let is_label = |label: &str| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        };
        let (text, build) = text.split_once('+').unwrap_or((text, "0"));
        if !build.split('.').all(is_label) {
            return None;
        }

        let (numbers, labels) = match text.split_once('-') {
            Some((numbers, labels)) => (numbers, Some(labels)),
            None => (text, None),
        };
        let numbers: Vec<_> = numbers
            .split('.')
            .map(whole_number)
            .collect::<Option<_>>()?;
        let before_release = labels
            .into_iter()
            .flat_map(|labels| labels.split('.'))
            .map(|label| {
                if !is_label(label) {
                    None
                } else if label.bytes().all(|byte| byte.is_ascii_digit()) {
                    whole_number(label).map(Label::Number)
                } else {
                    Some(Label::Text(label.to_owned()))
                }
            })
            .collect::<Option<_>>()?;
        Some(Self {
            numbers: numbers.try_into().ok()?,
            before_release,
        })
    }

    /// Whether `one` is newer than `other`. What is no version is older than all.
    pub(super) fn is_newer(one: &str, other: &str) -> bool {
        Self::parse(one) > Self::parse(other)
    }
}

/// Digits without a zero in front of them.
fn whole_number(text: &str) -> Option<u64> {
    let is_plain =
        text.bytes().all(|byte| byte.is_ascii_digit()) && (text == "0" || !text.starts_with('0'));
    text.parse()
        .ok()
        .filter(|number| is_plain && *number <= MAX_NUMBER)
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        // A version without labels comes after the ones that lead to it.
        let is_release = |version: &Self| version.before_release.is_empty();
        self.numbers
            .cmp(&other.numbers)
            .then_with(|| is_release(self).cmp(&is_release(other)))
            .then_with(|| self.before_release.cmp(&other.before_release))
    }
}

#[cfg(test)]
mod tests {
    use ring::signature::{Ed25519KeyPair, KeyPair as _};
    use rstest::rstest;
    use serde_json::json;

    use super::*;

    fn valid() -> Value {
        json!({
            "schemaVersion": 1,
            "id": "dice", "name": " Dice ", "version": "1.2.3",
            "description": "Roll.", "author": "alice", "license": "MIT",
            "minPlayers": 1, "maxPlayers": 4,
            "capabilities": { "ranking": true, "sound": 1 },
            "bundle": {
                "url": "https://example.com/dice.tar.gz", "sha256": "AB".repeat(32), "sizeBytes": 10,
            },
            "entry": {
                "server": "server.mjs", "client": "web/index.html",
                "icon": "web/icon.webp", "cover": "web/cover.webp",
            },
        })
    }

    fn with(path: &str, value: Value) -> Value {
        let mut manifest = valid();
        match path.split_once('.') {
            Some((outer, inner)) => manifest[outer][inner] = value,
            None => manifest[path] = value,
        }
        manifest
    }

    fn parse(manifest: &Value) -> Checked<Manifest> {
        Manifest::parse(manifest.to_string().as_bytes())
    }

    #[test]
    fn a_manifest_is_read_and_reads_the_same_after_it_was_stored() {
        let manifest = parse(&valid()).unwrap();

        assert_eq!(
            (manifest.name.as_str(), &manifest.homepage),
            ("Dice", &None)
        );
        assert_eq!(manifest.bundle.sha256, "ab".repeat(32));
        assert_eq!(manifest.capabilities.ranking, Some(true));
        let stored = serde_json::to_vec(&manifest).unwrap();
        assert_eq!(Manifest::parse(&stored).unwrap(), manifest);
    }

    #[rstest]
    #[case("schemaVersion", json!(2))]
    #[case("id", json!("Dice"))]
    #[case("id", json!("-dice"))]
    #[case("id", json!("d"))]
    #[case("id", json!("../dice"))]
    #[case("name", json!(" "))]
    #[case("name", json!("x".repeat(65)))]
    #[case("version", json!("1.2"))]
    #[case("version", json!("01.2.3"))]
    #[case("description", json!("x".repeat(501)))]
    #[case("author", json!(null))]
    #[case("license", json!(1))]
    #[case("homepage", json!("javascript:alert(1)"))]
    #[case("apiVersion", json!(3))]
    #[case("permissions", json!("ranking.read"))]
    #[case("permissions", json!(["ranking.read", "files.read"]))]
    #[case("permissions", json!(["realtime.direct"]))]
    #[case("optionalPermissions", json!([1]))]
    #[case("optionalPermissions", json!(["realtime.direct"]))]
    #[case("minPlayers", json!(0))]
    #[case("minPlayers", json!(5))]
    #[case("maxPlayers", json!(1.5))]
    #[case("capabilities", json!([]))]
    #[case("capabilities", json!({ "ranking": "yes" }))]
    #[case("bundle", json!(null))]
    #[case("bundle.url", json!("ftp://example.com/a"))]
    #[case("bundle.sha256", json!("ab"))]
    #[case("bundle.sha256", json!("z".repeat(64)))]
    #[case("bundle.sizeBytes", json!(0))]
    #[case("bundle.sizeBytes", json!(MAX_BUNDLE + 1))]
    #[case("entry", json!([]))]
    #[case("entry.server", json!("../server.mjs"))]
    #[case("entry.server", json!("/server.mjs"))]
    #[case("entry.server", json!("server.wasm"))]
    #[case("entry.client", json!("web\\index.html"))]
    #[case("entry.icon", json!("C:/icon.webp"))]
    #[case("entry.cover", json!("web//cover.webp"))]
    #[case("entry.simulation", json!("rules.wasm"))]
    #[case("signature", json!({ "publicKey": "a" }))]
    #[case("signature", json!({ "publicKey": "a", "value": "b" }))]
    fn a_manifest_that_is_not_all_right_is_refused(#[case] path: &str, #[case] value: Value) {
        let refused = parse(&with(path, value)).unwrap_err();
        assert_ne!(refused.to_string(), "");
    }

    #[test]
    fn what_is_no_manifest_is_refused() {
        assert!(Manifest::parse(b"<html>").is_err());
        assert!(Manifest::parse(b"[]").is_err());
    }

    #[test]
    fn a_game_that_does_not_say_what_it_needs_stands_for_what_there_was_then() {
        let silent = parse(&valid()).unwrap();
        assert_eq!(silent.permissions(), Permission::LEGACY.into());

        let modest = parse(&with("permissions", json!([]))).unwrap();
        assert!(modest.permissions().is_empty());
    }

    #[test]
    fn a_game_can_ask_for_more_than_it_needs() {
        let mut manifest = with("permissions", json!(["realtime.data"]));
        manifest["optionalPermissions"] = json!(["realtime.direct", "something.new"]);

        let asked = parse(&manifest).unwrap().optional_permissions;

        assert_eq!(asked, Some([OptionalPermission::RealtimeDirect].into()));
    }

    #[test]
    fn a_module_needs_the_second_version_of_the_interface() {
        let mut manifest = with("entry.server", json!("server.wasm"));
        manifest["apiVersion"] = json!(2);
        assert!(parse(&manifest).is_ok());
    }

    #[rstest]
    #[case(2, "realtime.data", "server/rules.wasm", true)]
    #[case(1, "realtime.data", "server/rules.wasm", false)]
    #[case(2, "ranking.read", "server/rules.wasm", false)]
    #[case(2, "realtime.data", "server/rules.mjs", false)]
    fn rules_that_are_calculated_on_the_server_are_a_module_of_a_real_time_game(
        #[case] api_version: u64,
        #[case] permission: &str,
        #[case] path: &str,
        #[case] is_fine: bool,
    ) {
        let mut manifest = with("entry.simulation", json!(path));
        manifest["apiVersion"] = json!(api_version);
        manifest["permissions"] = json!([permission]);

        let read = parse(&manifest);

        assert_eq!(read.is_ok(), is_fine);
        if let Ok(read) = read {
            assert_eq!(read.entry.simulation.as_deref(), Some(path));
        }
    }

    #[test]
    fn a_signature_is_checked_and_names_its_key() {
        const SPKI: &str = "302a300506032b6570032100";
        let pair = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let mut key: Vec<_> = (0..SPKI.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&SPKI[at..at + 2], 16).unwrap())
            .collect();
        key.extend(pair.public_key().as_ref());
        let key = BASE64_STANDARD.encode(key);
        let sign = |text: String| {
            let value = BASE64_STANDARD.encode(pair.sign(text.as_bytes()));
            json!({ "publicKey": key, "value": value })
        };
        let hash = "ab".repeat(32);

        let good = with("signature", sign(format!("dice\n1.2.3\n{hash}")));
        let other_version = with("signature", sign(format!("dice\n1.2.4\n{hash}")));

        assert_eq!(parse(&good).unwrap().signing_key(), Ok(Some(key.clone())));
        assert!(parse(&other_version).is_err());
        assert_eq!(parse(&valid()).unwrap().signing_key(), Ok(None));
    }

    #[test]
    fn versions_are_in_their_order() {
        let order = [
            "0.9.9",
            "1.0.0-1",
            "1.0.0-2",
            "1.0.0-10",
            "1.0.0-alpha",
            "1.0.0-alpha.1",
            "1.0.0-beta",
            "1.0.0",
            "1.0.1",
            "1.2.0",
            "1.10.0",
            "2.0.0",
        ];
        for pair in order.windows(2) {
            assert!(Version::is_newer(pair[1], pair[0]), "{pair:?}");
            assert!(!Version::is_newer(pair[0], pair[1]), "{pair:?}");
        }
        assert!(!Version::is_newer("1.0.0+2", "1.0.0+1"));
    }

    #[rstest]
    #[case("1")]
    #[case("1.2.3.4")]
    #[case("v1.2.3")]
    #[case("1.2.3-")]
    #[case("1.2.3-01")]
    #[case("1.2.3-a_b")]
    #[case("1.2.3+")]
    #[case("1.2.99999999999999999999")]
    #[case("1.+2.3")]
    fn what_is_no_version_is_none(#[case] text: &str) {
        assert_eq!(Version::parse(text), None);
    }
}
