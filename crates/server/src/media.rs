//! Runs `veyvox-media` and connects it to the calls.

use std::time::Duration;

use tokio::sync::mpsc;
use veyvox_link::process::{News, Program, keep_running};
use veyvox_protocol::media::{FromMedia, ToMedia};

use crate::Server;

/// What the program is called, next to this one.
pub(crate) const NAME: &str = "veyvox-media";
/// The settings that are for it.
pub(crate) const VARIABLES: [&str; 4] = [
    "MEDIA_PORT",
    "MEDIA_WORKERS",
    "MEDIA_LISTEN",
    "MEDIA_PUBLIC_HOST",
];

/// What it said and is not handed on yet.
const NEWS: usize = 256;

/// Starts it, and again whenever it ends. Without it everything but voice works.
pub fn start(server: &Server, program: Option<Program>) {
    let Some(program) = program else {
        tracing::warn!("{NAME} is not here, so there is no voice or video");
        return;
    };

    let app = server.app.clone();
    let metrics = server.metrics.clone();
    let (news, mut heard) = mpsc::channel::<News<ToMedia, FromMedia>>(NEWS);
    tokio::spawn(keep_running(program, news, |news| news));
    tokio::spawn(async move {
        let mut link = None;
        while let Some(news) = heard.recv().await {
            match news {
                News::Started(orders) => link = Some(orders),
                // Only now it takes them.
                News::Said(FromMedia::Started) => {
                    if let Some(link) = link.take() {
                        app.media_started(link);
                    }
                }
                News::Said(FromMedia::Tell { peer, event }) => app.heard_from_media(peer, event),
                News::Said(FromMedia::Workers(workers)) => metrics.set_media_workers(workers),
                News::Said(FromMedia::Recovered { milliseconds }) => {
                    metrics.count_media_recovery(Duration::from_millis(milliseconds));
                }
                News::Ended => {
                    metrics.media_stopped();
                    app.media_stopped();
                }
            }
        }
    });
}
