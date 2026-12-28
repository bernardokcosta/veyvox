//! What the operator decides, from the environment.

mod operations;

use std::{
    net::{IpAddr, Ipv4Addr},
    path::{Path, PathBuf},
    str::FromStr,
    time::Duration,
};

use veyvox_link::process::Program;
use veyvox_services::Settings;

use crate::{
    backups::BackupSettings,
    http::client_address::{BadProxy, TrustedProxies},
    media,
    metrics::MetricsSettings,
    play,
};

/// Names from before the project was called Veyvox. They still work.
const OLD_PREFIX: &str = "BACKSPACE_";
const PREFIX: &str = "VEYVOX_";
const SECRET_LENGTH: usize = 32;
const MAX_HOPS: usize = 4;
const HOUR_MS: i64 = 60 * 60 * 1000;

/// What the operator decided.
#[derive(Debug, Clone)]
pub struct Config {
    /// Where to listen.
    pub host: IpAddr,
    /// Where to listen.
    pub port: u16,
    /// The database.
    pub database: PathBuf,
    /// A database of Veyvox 1.x to start from.
    pub legacy_database: Option<PathBuf>,
    /// Copies of the database.
    pub backups: BackupSettings,
    /// Where to serve numbers about the server, if at all.
    pub metrics: Option<MetricsSettings>,
    /// Where records of what went wrong go.
    pub diagnostics: PathBuf,
    /// The built web client.
    pub web: PathBuf,
    /// Whose word is taken for where a request comes from.
    pub proxies: TrustedProxies,
    /// What carries voice and video, if it is here.
    pub media: Option<Program>,
    /// The program for real-time games, if it is here.
    pub play: Option<Program>,
    /// How often games look for newer versions of themselves.
    pub update_games_every: Duration,
    /// Only for tests.
    pub disable_rate_limits: bool,
    /// What the features need.
    pub settings: Settings,
}

/// Why the environment cannot be used.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// A value is missing.
    #[error("{0} is not set")]
    Missing(&'static str),
    /// A value is not one of its kind.
    #[error("{name} cannot be {value:?}: {reason}")]
    Invalid {
        /// Which one.
        name: &'static str,
        /// What it is.
        value: String,
        /// What it should be.
        reason: &'static str,
    },
    /// The secret could be guessed.
    #[error(
        "JWT_SECRET needs at least {SECRET_LENGTH} characters. Make one with: openssl rand -hex 32"
    )]
    WeakSecret,
    /// Anybody could read the metrics.
    #[error(
        "METRICS_HOST can be reached from other machines, so METRICS_TOKEN needs at least \
         {SECRET_LENGTH} characters. Make one with: openssl rand -hex 32"
    )]
    OpenMetrics,
    /// A proxy that cannot be trusted like this.
    #[error("TRUSTED_PROXY_ADDRESSES: {0}")]
    Proxy(#[from] BadProxy),
}

struct Environment<F>(F);

impl<F: Fn(&str) -> Option<String>> Environment<F> {
    /// A value, under its name of today or the one it had before.
    fn text(&self, name: &str) -> Option<String> {
        self.given(name).filter(|value| !value.is_empty())
    }

    /// The same, but an empty value is one too.
    fn given(&self, name: &str) -> Option<String> {
        let old = name
            .strip_prefix(PREFIX)
            .map(|rest| format!("{OLD_PREFIX}{rest}"));

        [Some(name), old.as_deref()]
            .into_iter()
            .flatten()
            .find_map(&self.0)
            .map(|value| value.trim().to_owned())
    }

    fn parse<T: FromStr>(
        &self,
        name: &'static str,
        default: T,
        reason: &'static str,
    ) -> Result<T, ConfigError> {
        self.text(name).map_or(Ok(default), |value| {
            value.parse().map_err(|_| ConfigError::Invalid {
                name,
                value,
                reason,
            })
        })
    }

    fn flag(&self, name: &'static str, default: bool) -> bool {
        self.text(name)
            .map_or(default, |value| value == "true" || value == "1")
    }

    fn path(&self, name: &str, default: impl FnOnce() -> PathBuf) -> PathBuf {
        self.text(name).map_or_else(default, PathBuf::from)
    }
}

impl Config {
    /// Reads it from variables, which `variable` looks up.
    ///
    /// # Errors
    ///
    /// Fails if something is missing or makes no sense, and says what.
    pub fn from_env(variable: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let environment = Environment(variable);

        let jwt_secret = environment
            .text("JWT_SECRET")
            .ok_or(ConfigError::Missing("JWT_SECRET"))?;
        if jwt_secret.len() < SECRET_LENGTH {
            return Err(ConfigError::WeakSecret);
        }

        let hops = environment.parse(
            "TRUSTED_PROXY_HOPS",
            1,
            "how many proxies there are, from 0 to 4",
        )?;
        if hops > MAX_HOPS {
            return Err(ConfigError::Invalid {
                name: "TRUSTED_PROXY_HOPS",
                value: hops.to_string(),
                reason: "how many proxies there are, from 0 to 4",
            });
        }

        let (database, legacy_database) =
            database_paths(environment.path("DB_PATH", || "data/veyvox.db".into()));
        let data = database
            .parent()
            .filter(|data| !data.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_owned();

        let setting = |name: &str| environment.text(name);
        let port = environment.parse("PORT", 3000, "a port, from 0 to 65535")?;

        Ok(Self {
            host: environment.parse(
                "HOST",
                Ipv4Addr::UNSPECIFIED.into(),
                "an address of this machine",
            )?,
            port,
            backups: operations::backups(&environment, data.join("backups"))?,
            metrics: operations::metrics(&environment, port)?,
            diagnostics: data.join("diagnostics"),
            web: environment.path("VEYVOX_WEB_DIR", || "packages/web/dist".into()),
            proxies: TrustedProxies::new(
                hops,
                environment.text("TRUSTED_PROXY_ADDRESSES").as_deref(),
            )?,
            media: Program::find(media::NAME, "MEDIA_PROGRAM", setting)
                .map(|program| program.with_settings(&media::VARIABLES, setting)),
            play: Program::find(play::NAME, "GAME_PROGRAM", setting)
                .map(|program| program.with_settings(&play::VARIABLES, setting)),
            update_games_every: operations::update_games_every(&environment)?,
            disable_rate_limits: environment.flag("DISABLE_RATE_LIMITS", false),
            database,
            legacy_database,
            settings: Settings {
                jwt_secret,
                session_seconds: session_length(environment.text("JWT_EXPIRES_IN"))?,
                uploads: environment.path("UPLOAD_DIR", || data.join("uploads")),
                public_origin: public_origin(&environment, port)?,
                game_host: environment.text("GAME_PUBLIC_HOST"),
                games: operations::games(&environment, data.join("games"))?,
                data,
                max_upload_size: environment.parse(
                    "MAX_UPLOAD_SIZE",
                    104_857_600,
                    "a size in bytes",
                )?,
                max_sticker_size: environment.parse(
                    "MAX_STICKER_SIZE",
                    5_242_880,
                    "a size in bytes",
                )?,
                upload_lifetime_ms: HOUR_MS
                    * i64::from(environment.parse::<u32>(
                        "TUS_EXPIRATION_HOURS",
                        24,
                        "a number of hours",
                    )?),
                gif_service: "https://api.klipy.com/api/v1".to_owned(),
                links_reach_this_machine: false,
                password_cost: 12,
                web_push: environment.flag("WEB_PUSH_ENABLED", true),
                registration_open: environment.flag("REGISTRATION_OPEN", true),
                release: operations::release(&environment)?,
            },
        })
    }
}

/// The address people reach the instance at.
fn public_origin(
    environment: &Environment<impl Fn(&str) -> Option<String>>,
    port: u16,
) -> Result<String, ConfigError> {
    const NAME: &str = "PUBLIC_ORIGIN";

    let Some(origin) = environment.text(NAME) else {
        return Ok(environment.text("DOMAIN").map_or_else(
            || format!("http://localhost:{port}"),
            |domain| format!("https://{domain}"),
        ));
    };
    if !origin.starts_with("https://") && !origin.starts_with("http://") {
        return Err(ConfigError::Invalid {
            name: NAME,
            value: origin,
            reason: "an address such as https://example.com",
        });
    }
    Ok(origin.trim_end_matches('/').to_owned())
}

/// Where the database is, and where the one of Veyvox 1.x would be. `DB_PATH` may
/// still name the old one.
fn database_paths(path: PathBuf) -> (PathBuf, Option<PathBuf>) {
    const LEGACY: &str = "backspace.db";

    if path.file_name().is_some_and(|name| name == LEGACY) {
        return (path.with_file_name("veyvox.db"), Some(path));
    }
    let legacy = path.with_file_name(LEGACY);
    (path, Some(legacy))
}

/// Seconds in `30d`, `12h`, `45m`, `90s`, or milliseconds as a bare number, which is
/// how the value was read before.
fn session_length(value: Option<String>) -> Result<i64, ConfigError> {
    const DAY: i64 = 24 * 60 * 60;
    let Some(value) = value else {
        return Ok(30 * DAY);
    };

    let digits = value.trim_end_matches(|character: char| !character.is_ascii_digit());
    let unit = value.get(digits.len()..).map_or_default(str::trim);
    let seconds = match unit {
        "" => return parse_length(digits, &value).map(|milliseconds| milliseconds / 1000),
        "s" => 1,
        "m" => 60,
        "h" => 60 * 60,
        "d" => DAY,
        "w" => 7 * DAY,
        "y" => 365 * DAY,
        _ => 0,
    };
    parse_length(digits, &value)?
        .checked_mul(seconds)
        .filter(|length| *length > 0)
        .ok_or_else(|| bad_length(&value))
}

fn parse_length(digits: &str, value: &str) -> Result<i64, ConfigError> {
    digits.parse().map_err(|_| bad_length(value))
}

fn bad_length(value: &str) -> ConfigError {
    ConfigError::Invalid {
        name: "JWT_EXPIRES_IN",
        value: value.to_owned(),
        reason: "a time such as 30d or 12h",
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use rstest::rstest;

    use super::*;

    fn read(variables: &[(&str, &str)]) -> Result<Config, ConfigError> {
        Config::from_env(|name| {
            let secret = ("JWT_SECRET", &*"s".repeat(32));
            variables
                .iter()
                .chain([&secret])
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_owned())
        })
    }

    #[test]
    fn only_a_secret_is_needed() {
        let config = read(&[]).unwrap();

        assert_eq!(
            (config.port, config.database),
            (3000, PathBuf::from("data/veyvox.db"))
        );
        assert_eq!(
            config.legacy_database,
            Some(PathBuf::from("data/backspace.db"))
        );
        assert_eq!(config.settings.session_seconds, 2_592_000);
    }

    #[test]
    fn a_path_to_the_old_database_puts_the_new_one_beside_it() {
        let config = read(&[("DB_PATH", "/app/data/backspace.db")]).unwrap();

        assert_eq!(config.database, PathBuf::from("/app/data/veyvox.db"));
        assert_eq!(
            config.legacy_database,
            Some(PathBuf::from("/app/data/backspace.db"))
        );
        assert_eq!(config.backups.directory, PathBuf::from("/app/data/backups"));
    }

    #[test]
    fn games_are_beside_the_database_and_the_first_ones_come_by_themselves() {
        let config = read(&[("DB_PATH", "/app/data/veyvox.db")]).unwrap();

        let games = config.settings.games;
        assert_eq!(games.directory, PathBuf::from("/app/data/games"));
        assert_eq!(games.memory, 128 * 1024 * 1024);
        assert!(games.juno.is_some() && games.jolf.is_some());
        assert!(!games.from_this_machine);
        assert_eq!(config.update_games_every, Duration::from_hours(6));
    }

    #[test]
    fn an_operator_decides_about_games() {
        let config = read(&[
            ("GAMES_DATA_DIR", "/games"),
            ("GAME_ENGINE", "/engine.wasm"),
            ("GAMES_PLUGIN_MEMORY_MB", "8"),
            ("GAMES_AUTO_UPDATE_INTERVAL_MS", "60000"),
            ("DEFAULT_JUNO_MANIFEST_URL", ""),
            ("DEFAULT_JOLF_MANIFEST_URL", "https://example.com/jolf.json"),
        ])
        .unwrap();

        let games = config.settings.games;
        assert_eq!(games.directory, PathBuf::from("/games"));
        assert_eq!(games.engine, Some(PathBuf::from("/engine.wasm")));
        // A game does not start with less.
        assert_eq!(games.memory, 32 * 1024 * 1024);
        assert_eq!(games.juno, None);
        assert_eq!(games.jolf.as_deref(), Some("https://example.com/jolf.json"));
        assert_eq!(config.update_games_every, Duration::from_mins(1));
    }

    #[test]
    fn a_name_from_before_still_works() {
        assert_eq!(
            read(&[("BACKSPACE_WEB_DIR", "web")]).unwrap().web,
            PathBuf::from("web")
        );
        assert_eq!(
            read(&[("BACKSPACE_WEB_DIR", "old"), ("VEYVOX_WEB_DIR", "new")])
                .unwrap()
                .web,
            PathBuf::from("new")
        );
    }

    #[rstest]
    #[case::short_secret("JWT_SECRET", "short", "JWT_SECRET needs at least 32 characters")]
    #[case::port("PORT", "http", "PORT cannot be \"http\"")]
    #[case::hops("TRUSTED_PROXY_HOPS", "5", "TRUSTED_PROXY_HOPS cannot be \"5\"")]
    #[case::session("JWT_EXPIRES_IN", "soon", "JWT_EXPIRES_IN cannot be \"soon\"")]
    #[case::origin(
        "PUBLIC_ORIGIN",
        "chat.example.com",
        "PUBLIC_ORIGIN cannot be \"chat.example.com\""
    )]
    #[case::proxy("TRUSTED_PROXY_ADDRESSES", "example.com", "TRUSTED_PROXY_ADDRESSES")]
    #[case::source("VEYVOX_SOURCE_URL", "example.com", "VEYVOX_SOURCE_URL cannot be")]
    #[case::never("BACKUP_INTERVAL_HOURS", "0", "BACKUP_INTERVAL_HOURS cannot be \"0\"")]
    #[case::game_memory(
        "GAMES_PLUGIN_MEMORY_MB",
        "much",
        "GAMES_PLUGIN_MEMORY_MB cannot be \"much\""
    )]
    #[case::metrics("METRICS_PORT", "3000", "METRICS_PORT cannot be \"3000\"")]
    fn a_wrong_value_is_named(#[case] name: &str, #[case] value: &str, #[case] expected: &str) {
        let error = read(&[(name, value)]).unwrap_err().to_string();

        assert!(error.starts_with(expected), "{error}");
    }

    #[rstest]
    #[case::neither(&[("PORT", "3005")], "http://localhost:3005")]
    #[case::a_domain(&[("DOMAIN", "chat.example.com")], "https://chat.example.com")]
    #[case::both(
        &[("DOMAIN", "example.com"), ("PUBLIC_ORIGIN", "http://192.0.2.1:8443/")],
        "http://192.0.2.1:8443"
    )]
    fn people_reach_it_where_the_operator_says(
        #[case] variables: &[(&str, &str)],
        #[case] origin: &str,
    ) {
        assert_eq!(read(variables).unwrap().settings.public_origin, origin);
    }

    #[rstest]
    #[case("30d", 2_592_000)]
    #[case("12h", 43_200)]
    #[case("90 s", 90)]
    #[case("60000", 60)]
    fn a_session_lasts_as_long_as_it_says(#[case] value: &str, #[case] seconds: i64) {
        assert_eq!(
            read(&[("JWT_EXPIRES_IN", value)])
                .unwrap()
                .settings
                .session_seconds,
            seconds
        );
    }

    #[test]
    fn backups_are_made_daily_unless_the_operator_says_otherwise() {
        let backups = read(&[]).unwrap().backups;
        assert_eq!(backups.every, Some(Duration::from_hours(24)));
        assert_eq!(backups.keep.scheduled, 7);

        let hourly = [("BACKUP_INTERVAL_HOURS", "1"), ("BACKUP_DIR", "/copies")];
        let backups = read(&hourly).unwrap().backups;
        assert_eq!(backups.every, Some(Duration::from_hours(1)));
        assert_eq!(backups.directory, PathBuf::from("/copies"));

        let backups = read(&[("BACKUP_DISABLED", "true")]).unwrap().backups;
        assert_eq!(backups.every, None);
    }

    #[test]
    fn metrics_are_for_this_machine_unless_there_is_a_strong_token() {
        const TOKEN: &str = "0123456789abcdef0123456789abcdef";
        let metrics = |more: &[(&str, &str)]| {
            let variables = [&[("METRICS_PORT", "9464")], more].concat();
            read(&variables).map(|config| config.metrics.unwrap())
        };

        assert!(read(&[]).unwrap().metrics.is_none());
        assert!(metrics(&[]).unwrap().host.is_loopback());
        assert!(metrics(&[("METRICS_HOST", "localhost")]).is_ok());
        assert!(metrics(&[("METRICS_HOST", "0.0.0.0")]).is_err());
        let weak = [("METRICS_HOST", "0.0.0.0"), ("METRICS_TOKEN", "weak")];
        assert!(metrics(&weak).is_err());
        let strong = [("METRICS_HOST", "0.0.0.0"), ("METRICS_TOKEN", TOKEN)];
        assert_eq!(metrics(&strong).unwrap().token.as_deref(), Some(TOKEN));
    }
}
