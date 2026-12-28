//! Starts the server, or does one thing with its data.

use std::{env, net::SocketAddr, path::Path, process::ExitCode};

use anyhow::{Context as _, bail};
use axum::serve::ListenerExt as _;
use tokio::net::TcpListener;
use tracing_subscriber::{EnvFilter, layer::SubscriberExt as _, util::SubscriberInitExt as _};
use veyvox::{
    Server, backups,
    config::Config,
    diagnostics::{Event, Recorder, Source, record_panics},
    jobs, metrics, router,
};
use veyvox_services::App;
use veyvox_store::{
    Options, Store,
    backups::Reason,
    convert::{Kind, convert, examine},
};

const USAGE: &str = "Usage:
  veyvox                       run the server
  veyvox convert <old> <new>   make a new database from one of Veyvox 1.x
  veyvox backup                make a copy of the database, also while the server runs
  veyvox check <file>          read a whole database and say whose it is: current or legacy
  veyvox version               say which version this is
  veyvox health                ask the server on this machine whether it is well";

#[tokio::main]
async fn main() -> ExitCode {
    dotenvy::dotenv().ok();
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let recorder = Recorder::default();
    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer())
        .with(recorder.clone())
        .init();

    match run(env::args().skip(1).collect(), recorder).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!("{error:#}");
            ExitCode::FAILURE
        }
    }
}

async fn run(arguments: Vec<String>, recorder: Recorder) -> anyhow::Result<()> {
    match arguments
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        [] => serve(recorder).await,
        ["convert", old, new] => convert_database(Path::new(old), Path::new(new)),
        ["backup"] => make_backup().await,
        ["check", database] => check_database(Path::new(database)),
        ["version"] => {
            println!("{}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        ["health"] => check_health().await,
        _ => bail!("{USAGE}"),
    }
}

async fn serve(recorder: Recorder) -> anyhow::Result<()> {
    let mut config = Config::from_env(|name| env::var(name).ok())?;
    let database = config.database.clone();

    if let Some(legacy) = config
        .legacy_database
        .as_deref()
        .filter(|legacy| legacy.exists() && !database.exists())
    {
        tracing::info!(
            "this instance still has a database of Veyvox 1.x; it is read, never changed"
        );
        convert_database(legacy, &database)?;
    }

    if config.settings.games.engine.is_none() {
        tracing::warn!(
            "games written in JavaScript cannot be played: veyvox-game-js.wasm is neither beside this program nor named by GAME_ENGINE"
        );
    }

    let store = open(&config)?;
    let app = App::open(store, config.settings.clone()).await?;

    let address = SocketAddr::new(config.host, config.port);
    let listener = TcpListener::bind(address)
        .await
        .with_context(|| format!("cannot listen on {address}"))?;
    tracing::info!("Veyvox {} listens on {address}", env!("CARGO_PKG_VERSION"));

    let (media, play) = (config.media.clone(), config.play.clone());
    let metrics = bind_metrics(&mut config).await;
    let server = Server::new(app.clone(), config);
    if let Some(listener) = metrics {
        metrics::serve(&server, listener);
    }
    let diagnostics = server.diagnostics.clone();
    recorder.record_in(diagnostics.clone());
    record_panics(recorder);
    diagnostics.record(
        Source::Server,
        &Event::started(&server.app.settings.release.version),
    );
    jobs::start(&server);
    veyvox::media::start(&server, media);
    veyvox::play::start(&app, play);
    axum::serve(
        // Without it a small message waits for the answer to the one before.
        listener.tap_io(|stream| {
            if let Err(error) = stream.set_nodelay(true) {
                tracing::debug!(%error, "a connection keeps its delay");
            }
        }),
        router(server).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown({
        let app = app.clone();
        async move {
            wait_for_the_end().await;
            tracing::info!("shutting down");
            app.hub.close();
        }
    })
    .await?;
    app.stop_games().await;

    diagnostics.record(Source::Server, &Event::stopped());
    tokio::task::spawn_blocking(move || diagnostics.flush()).await?;
    Ok(())
}

/// Opens the database, and copies it before if this version changes its schema.
fn open(config: &Config) -> anyhow::Result<Store> {
    let copies = config.backups.copies();
    let copy = copies.free_path(Reason::PreMigration)?;
    let options = Options {
        snapshot_before_migration: Some(copy.clone()),
        ..Options::default()
    };
    let store = Store::open(&config.database, &options)
        .with_context(|| format!("cannot open {}", config.database.display()))?;

    if copy.exists() {
        tracing::info!(path = %copy.display(), "the database was copied before its schema changed");
        copies.prune(Reason::PreMigration)?;
        tokio::spawn(config.backups.clone().take_away(copy));
    }
    Ok(store)
}

/// The port of the metrics. If it cannot be used the server runs without them: it is
/// there for people, not for its numbers.
async fn bind_metrics(config: &mut Config) -> Option<TcpListener> {
    let settings = config.metrics.as_ref()?;
    let address = SocketAddr::new(settings.host, settings.port);
    match TcpListener::bind(address).await {
        Ok(listener) => {
            tracing::info!("metrics are served on {address}");
            Some(listener)
        }
        Err(error) => {
            tracing::error!(%error, "metrics stay off, because {address} cannot be used");
            config.metrics = None;
            None
        }
    }
}

/// Copies the database because somebody wants it. The server may run meanwhile.
async fn make_backup() -> anyhow::Result<()> {
    let config = Config::from_env(|name| env::var(name).ok())?;
    let path = backups::make(&config, Reason::Manual).await?;
    config.backups.clone().take_away(path.clone()).await;

    tracing::info!("{} is ready", path.display());
    Ok(())
}

fn convert_database(old: &Path, new: &Path) -> anyhow::Result<()> {
    let report = convert(old, new).with_context(|| format!("cannot convert {}", old.display()))?;

    for table in report
        .tables
        .iter()
        .filter(|table| table.rows + table.skipped > 0)
    {
        tracing::info!(
            "{}: {} rows, {} left out",
            table.table,
            table.rows,
            table.skipped
        );
    }
    tracing::info!("{} is ready", new.display());
    Ok(())
}

/// For the scripts of the operator, which decide by the word this prints.
fn check_database(database: &Path) -> anyhow::Result<()> {
    let kind = examine(database).with_context(|| format!("cannot use {}", database.display()))?;

    println!(
        "{}",
        match kind {
            Kind::Current => "current",
            Kind::Legacy => "legacy",
        }
    );
    Ok(())
}

/// For the health check of a container, which has no other program to ask with.
async fn check_health() -> anyhow::Result<()> {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    let config = Config::from_env(|name| env::var(name).ok())?;
    let host = if config.host.is_unspecified() {
        [127, 0, 0, 1].into()
    } else {
        config.host
    };
    let mut stream = tokio::net::TcpStream::connect((host, config.port)).await?;
    stream
        .write_all(b"GET /api/health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .await?;

    let mut answer = String::new();
    stream.read_to_string(&mut answer).await?;
    if !answer.starts_with("HTTP/1.1 200") {
        bail!(
            "the server answered: {}",
            answer.lines().next().unwrap_or_default()
        );
    }
    Ok(())
}

#[cfg(unix)]
async fn wait_for_the_end() {
    use tokio::signal::unix::{SignalKind, signal};

    let Ok(mut terminate) = signal(SignalKind::terminate()) else {
        return drop(tokio::signal::ctrl_c().await);
    };
    tokio::select! {
        _ = terminate.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
    }
}

#[cfg(not(unix))]
async fn wait_for_the_end() {
    drop(tokio::signal::ctrl_c().await);
}
