//! What the benchmarks need that is not JavaScript: synthetic data, the database under
//! load, and a bad network. Started by `benchmarks/bench.mjs`, see `benchmarks/README.md`. Being an
//! example, it is in no release.
//!
//! `benchmark prepare <new directory> <people> <channels> <messages> <seed>`
//! `benchmark database <that directory> <warm-up seconds> <seconds>`
//! `benchmark network <address> <first port> <ports> <delay ms> <jitter ms> <loss %> <kbit/s>`
//!
//! All answer with JSON on the standard output. `JWT_SECRET` signs the sessions.

mod database;
mod network;
mod prepare;
mod samples;

use std::{env, path::Path, str::FromStr, time::Duration};

use anyhow::{Context as _, Result, bail};
use veyvox::config::Config;
use veyvox_services::{App, Settings};
use veyvox_store::{Options, Store};

/// Passwords of people who only exist here need not be hard to guess.
const PASSWORD_COST: u32 = 4;

#[tokio::main]
async fn main() -> Result<()> {
    let arguments: Vec<_> = env::args().skip(1).collect();
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    let answer = match arguments[..] {
        ["prepare", directory, people, channels, messages, seed] => {
            let amount = prepare::Amount {
                people: number(people)?,
                channels: number(channels)?,
                messages: number(messages)?,
                seed: number(seed)?,
            };
            prepare::run(Path::new(directory), secret()?, &amount).await?
        }
        ["database", directory, warm_up, seconds] => {
            let (warm_up, seconds) = (number(warm_up)?, number(seconds)?);
            database::run(Path::new(directory), secret()?, warm_up, seconds).await?
        }
        [
            "network",
            target,
            port,
            ports,
            delay,
            jitter,
            loss,
            kilobits,
        ] => {
            let first: u16 = number(port)?;
            let ports: Vec<_> = (first..).take(number(ports)?).collect();
            let conditions = network::Conditions {
                delay: Duration::from_millis(number(delay)?),
                jitter: Duration::from_millis(number(jitter)?),
                loss: number::<f64>(loss)? / 100.0,
                bits_per_second: number::<f64>(kilobits)? * 1000.0,
            };
            return network::run(target.parse()?, &ports, conditions);
        }
        _ => bail!("see the top of crates/server/examples/benchmark/main.rs"),
    };
    println!("{answer:#}");
    Ok(())
}

fn number<T: FromStr>(text: &str) -> Result<T> {
    text.parse()
        .ok()
        .with_context(|| format!("{text} is no number that makes sense here"))
}

fn secret() -> Result<String> {
    env::var("JWT_SECRET").context("JWT_SECRET is not set")
}

/// Opens the database in a directory the way the server does. Nothing else that is set on
/// this computer has a say.
async fn open(directory: &Path, secret: String) -> Result<App> {
    let config = Config::from_env(|name| match name {
        "DB_PATH" => Some(directory.join("veyvox.db").display().to_string()),
        "UPLOAD_DIR" => Some(directory.join("uploads").display().to_string()),
        "JWT_SECRET" => Some(secret.clone()),
        _ => None,
    })?;
    let settings = Settings {
        password_cost: PASSWORD_COST,
        ..config.settings
    };
    let store = Store::open(&config.database, &Options::default())?;
    Ok(App::open(store, settings).await?)
}

#[cfg(test)]
mod tests {
    use serde_json::Value;
    use tempfile::TempDir;

    use super::*;

    const SECRET: &str = "0123456789abcdef0123456789abcdef";
    const AMOUNT: prepare::Amount = prepare::Amount {
        people: 12,
        channels: 3,
        messages: 1_500,
        seed: 7,
    };

    async fn prepared(parent: &TempDir, name: &str) -> Value {
        prepare::run(&parent.path().join(name), SECRET.to_owned(), &AMOUNT)
            .await
            .unwrap()
    }

    async fn texts(parent: &TempDir, name: &str) -> Vec<String> {
        let app = open(&parent.path().join(name), SECRET.to_owned())
            .await
            .unwrap();
        app.store
            .read(|connection| {
                let mut query = connection.prepare("SELECT content FROM messages ORDER BY id")?;
                let rows = query.query_map([], |row| row.get(0))?;
                Ok::<_, veyvox_store::StoreError>(rows.collect::<Result<_, _>>()?)
            })
            .await
            .unwrap()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_same_seed_makes_the_same_messages() {
        let parent = TempDir::new().unwrap();
        let made = prepared(&parent, "one").await;
        prepared(&parent, "two").await;

        let messages = texts(&parent, "one").await;
        assert_eq!(messages.len(), AMOUNT.messages);
        assert_eq!(messages, texts(&parent, "two").await);
        assert_eq!(made["people"].as_array().unwrap().len(), AMOUNT.people);
        assert_eq!(
            made["channelIds"].as_array().unwrap().len(),
            AMOUNT.channels
        );
        // Ten people are in a group, so the last two are in another one.
        let group = |index: usize| made["people"][index]["groupChannelId"].clone();
        assert_eq!(group(0), group(9));
        assert_ne!(group(0), group(10));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn data_is_only_made_in_a_new_directory() {
        let parent = TempDir::new().unwrap();
        let refused = prepare::run(parent.path(), SECRET.to_owned(), &AMOUNT).await;
        assert!(refused.unwrap_err().to_string().contains("new directory"));
        let refused = database::run(parent.path(), SECRET.to_owned(), 0, 1).await;
        assert!(refused.unwrap_err().to_string().contains("prepare"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_short_run_measures_everything_and_finds_the_database_right() {
        let parent = TempDir::new().unwrap();
        prepared(&parent, "data").await;
        let result = database::run(&parent.path().join("data"), SECRET.to_owned(), 0, 1)
            .await
            .unwrap();

        let scenarios = &result["scenarios"];
        for name in [
            "write_alone",
            "write_together",
            "mixed",
            "mixed_during_backup",
        ] {
            assert!(
                scenarios[name]["writeMs"]["p95"].is_f64(),
                "{name}: {result}"
            );
        }
        for name in ["read_alone", "read_together", "mixed"] {
            assert!(
                scenarios[name]["readMs"]["p95"].is_f64(),
                "{name}: {result}"
            );
        }
        assert!(scenarios["mixed_during_backup"]["backup"]["bytes"].as_u64() > Some(0));
        assert_eq!(result["checks"]["bad_change_harms_no_other"], true);
        assert_eq!(result["checks"]["backup_can_be_restored"], true);
        assert_eq!(result["checks"]["messages"]["isRight"], true);
    }
}
