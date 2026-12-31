//! What the operator decides about running the instance, not about what it does.

use std::{
    net::{IpAddr, Ipv4Addr},
    num::NonZeroU32,
    path::PathBuf,
    time::Duration,
};

use veyvox_protocol::admin::Channel;
use veyvox_services::{games::GameSettings, instance::updates::ReleaseSettings};
use veyvox_store::backups::Keep;

use super::{ConfigError, Environment, SECRET_LENGTH};
use crate::{backups::BackupSettings, metrics::MetricsSettings};

/// Where the source of this version is. The licence asks for offering it to everybody
/// who uses the instance, so whoever changes Veyvox has to name another address.
const SOURCE: &str = "https://github.com/bernardokcosta/veyvox";
const NEWEST_RELEASE: &str = "https://api.github.com/repos/bernardokcosta/veyvox/releases/latest";
const LAST_RELEASES: &str =
    "https://api.github.com/repos/bernardokcosta/veyvox/releases?per_page=20";

pub(super) fn release(
    environment: &Environment<impl Fn(&str) -> Option<String>>,
) -> Result<ReleaseSettings, ConfigError> {
    const NAME: &str = "VEYVOX_SOURCE_URL";

    let source_url = environment.text(NAME).unwrap_or_else(|| SOURCE.to_owned());
    if !source_url.starts_with("https://") && !source_url.starts_with("http://") {
        return Err(ConfigError::Invalid {
            name: NAME,
            value: source_url,
            reason: "an address such as https://example.com",
        });
    }

    Ok(ReleaseSettings {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        commit: environment.text("VEYVOX_COMMIT"),
        source_url,
        check: environment.flag("VEYVOX_UPDATE_CHECK", true),
        channel: match environment.text("VEYVOX_INSTALL_CHANNEL").as_deref() {
            Some("prebuilt") => Channel::Prebuilt,
            Some("source") => Channel::Source,
            _ => Channel::Unknown,
        },
        newest: NEWEST_RELEASE.to_owned(),
        all: LAST_RELEASES.to_owned(),
        updater: environment.path("UPDATER_DIR", || "updater".into()),
    })
}

/// The module that runs games written in JavaScript, next to this program.
const GAME_ENGINE: &str = "veyvox-game-js.wasm";
const JUNO: &str = "https://raw.githubusercontent.com/bernardokcosta/Juno/main/manifest.json";
const JOLF: &str = "https://raw.githubusercontent.com/bernardokcosta/Jolf/main/manifest.json";

pub(super) fn games(
    environment: &Environment<impl Fn(&str) -> Option<String>>,
    default: PathBuf,
) -> Result<GameSettings, ConfigError> {
    const LEAST_MEMORY: usize = 32;
    let beside = || {
        let path = std::env::current_exe().ok()?.with_file_name(GAME_ENGINE);
        path.exists().then_some(path)
    };
    // One that is set to nothing is not wanted.
    let manifest = |name, default: &str| {
        let address = environment
            .given(name)
            .unwrap_or_else(|| default.to_owned());
        (!address.is_empty()).then_some(address)
    };

    let memory = environment
        .parse("GAMES_PLUGIN_MEMORY_MB", 128, "a size in MiB")?
        .max(LEAST_MEMORY);
    Ok(GameSettings {
        directory: environment.path("GAMES_DATA_DIR", || default),
        engine: environment
            .text("GAME_ENGINE")
            .map(PathBuf::from)
            .or_else(beside),
        memory: memory.saturating_mul(1024 * 1024),
        juno: manifest("DEFAULT_JUNO_MANIFEST_URL", JUNO),
        jolf: manifest("DEFAULT_JOLF_MANIFEST_URL", JOLF),
        from_this_machine: environment.flag("GAMES_FROM_THIS_MACHINE", false),
        idle: Duration::from_mins(1),
        restart_wait: Duration::from_secs(1),
    })
}

/// How often games look for newer versions of themselves.
pub(super) fn update_games_every(
    environment: &Environment<impl Fn(&str) -> Option<String>>,
) -> Result<Duration, ConfigError> {
    const DEFAULT: Duration = Duration::from_hours(6);

    let milliseconds = environment.parse(
        "GAMES_AUTO_UPDATE_INTERVAL_MS",
        0,
        "a number of milliseconds",
    )?;
    Ok(if milliseconds == 0 {
        DEFAULT
    } else {
        Duration::from_millis(milliseconds)
    })
}

pub(super) fn backups(
    environment: &Environment<impl Fn(&str) -> Option<String>>,
    default: PathBuf,
) -> Result<BackupSettings, ConfigError> {
    const HOUR: Duration = Duration::from_hours(1);
    let count = |name, default| environment.parse(name, default, "how many copies to keep");

    let hours: NonZeroU32 = environment.parse(
        "BACKUP_INTERVAL_HOURS",
        NonZeroU32::MIN.saturating_add(23),
        "a number of hours, from 1",
    )?;
    let is_disabled = environment.flag("BACKUP_DISABLED", false);
    Ok(BackupSettings {
        directory: environment.path("BACKUP_DIR", || default),
        keep: Keep {
            pre_migration: count("BACKUP_KEEP_PREMIGRATION", 5)?,
            scheduled: count("BACKUP_KEEP_SCHEDULED", 7)?,
            manual: count("BACKUP_KEEP_MANUAL", 10)?,
        },
        every: (!is_disabled).then(|| HOUR * hours.get()),
        offsite: environment.text("BACKUP_OFFSITE_CMD"),
    })
}

/// Metrics are off without `METRICS_PORT`, and for this machine alone without
/// `METRICS_HOST`.
pub(super) fn metrics(
    environment: &Environment<impl Fn(&str) -> Option<String>>,
    server_port: u16,
) -> Result<Option<MetricsSettings>, ConfigError> {
    const PORT: &str = "METRICS_PORT";
    const HOST: &str = "METRICS_HOST";

    let port = environment.parse(PORT, 0, "a port, from 0 to 65535")?;
    if port == 0 {
        return Ok(None);
    }
    if port == server_port {
        return Err(ConfigError::Invalid {
            name: PORT,
            value: port.to_string(),
            reason: "it has to differ from PORT, which others reach through your proxy",
        });
    }

    let host = match environment.text(HOST).as_deref() {
        Some("localhost") => Ipv4Addr::LOCALHOST.into(),
        _ => environment.parse::<IpAddr>(
            HOST,
            Ipv4Addr::LOCALHOST.into(),
            "an address of this machine",
        )?,
    };
    let token = environment.text("METRICS_TOKEN");
    let is_strong = token
        .as_ref()
        .is_some_and(|token| token.len() >= SECRET_LENGTH);
    if !host.is_loopback() && !is_strong {
        return Err(ConfigError::OpenMetrics);
    }
    Ok(Some(MetricsSettings { host, port, token }))
}
