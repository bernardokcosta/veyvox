//! The Veyvox server: HTTP and WebSocket in front of [`veyvox_services`].
//!
//! Handlers here read a request, call one service and write its answer. What is
//! allowed and what happens is decided there.

pub mod backups;
pub mod config;
pub mod diagnostics;
mod http;
pub mod jobs;
pub mod media;
pub mod metrics;
pub mod play;
mod processes;
mod ws;

use std::sync::Arc;

pub use http::router;
use veyvox_domain::ids::UserId;
use veyvox_services::{App, limits::Limit, voice::MAX_BOT_SEATS};

use crate::{
    config::Config,
    diagnostics::{Diagnostics, Room},
    http::limits::HttpLimits,
    metrics::Metrics,
};

/// How many packets of sound a bot sends a second, of 20 ms each, in every channel it can
/// be in.
const BOT_PACKETS: u32 = 1250;
const _: () = assert!(BOT_PACKETS == 50 * MAX_BOT_SEATS as u32);

/// What a handler works with. Cheap to clone; all clones are the same.
#[derive(Clone)]
pub struct Server(Arc<Parts>);

/// The parts of a [`Server`].
pub struct Parts {
    /// What it does.
    pub app: App,
    /// What the operator decided.
    pub config: Config,
    /// What went wrong.
    pub diagnostics: Diagnostics,
    metrics: Metrics,
    limits: HttpLimits,
    /// Events of clients that are soon out of date, such as somebody typing.
    passing_events: Limit<UserId>,
    /// Sound that bots send, packet by packet.
    bot_sounds: Limit<UserId>,
    /// All others.
    events: Limit<UserId>,
    bots: ws::BotConnections,
}

impl std::ops::Deref for Server {
    type Target = Parts;

    fn deref(&self) -> &Parts {
        &self.0
    }
}

impl Server {
    /// A server for an app.
    #[must_use]
    pub fn new(app: App, config: Config) -> Self {
        let limits = HttpLimits::new(!config.disable_rate_limits);
        let metrics = Metrics::new(config.metrics.is_some());
        let diagnostics = Diagnostics::start(config.diagnostics.clone(), Room::default());
        Self(Arc::new(Parts {
            app,
            config,
            diagnostics,
            metrics,
            limits,
            passing_events: Limit::new(60, 10.0),
            // Packets of 20 ms for every channel a bot can be in, and a second ahead.
            bot_sounds: Limit::new(2 * BOT_PACKETS, f64::from(BOT_PACKETS)),
            events: Limit::new(60, 10.0),
            bots: ws::BotConnections::default(),
        }))
    }
}
