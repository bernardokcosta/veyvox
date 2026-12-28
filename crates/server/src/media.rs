//! Runs `veyvox-media` and connects it to the calls.

use veyvox_protocol::media::{FromMedia, ToMedia};
use veyvox_services::App;

use crate::processes::{News, Program, keep_running};

/// What the program is called, next to this one.
pub(crate) const NAME: &str = "veyvox-media";
/// The settings that are for it.
pub(crate) const VARIABLES: [&str; 4] = [
    "MEDIA_PORT",
    "MEDIA_WORKERS",
    "MEDIA_LISTEN",
    "MEDIA_PUBLIC_HOST",
];

/// Starts it, and again whenever it ends. Without it everything but voice works.
pub fn start(app: &App, program: Option<Program>) {
    let Some(program) = program else {
        tracing::warn!("{NAME} is not here, so there is no voice or video");
        return;
    };

    let app = app.clone();
    tokio::spawn(async move {
        let mut link = None;
        keep_running::<ToMedia, FromMedia>(program, |news| match news {
            News::Started(orders) => link = Some(orders),
            // Only now its ports are open.
            News::Said(FromMedia::Started) => {
                if let Some(link) = link.take() {
                    app.media_started(link);
                }
            }
            News::Said(message) => app.heard_from_media(message),
            News::Ended => app.media_stopped(),
        })
        .await;
    });
}
