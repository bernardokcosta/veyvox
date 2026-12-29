//! Sockets over the same client as all requests, and what else only a computer or a phone has.

use std::io;

use futures_util::{SinkExt as _, StreamExt as _};
use reqwest::{
    StatusCode, Upgraded,
    header::{CONNECTION, SEC_WEBSOCKET_ACCEPT, SEC_WEBSOCKET_KEY, SEC_WEBSOCKET_VERSION, UPGRADE},
    redirect::Policy,
};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{
        Message,
        handshake::{client::generate_key, derive_accept_key},
        protocol::Role,
    },
};

use crate::Origin;

/// How often a picture may be somewhere else.
const MOST_REDIRECTS: usize = 5;

/// Says what encrypts connections. Every client needs it, however often it is called.
pub fn prepare_encryption() {
    #[expect(
        deprecated,
        reason = "the other provider is a C library that needs a C toolchain to build"
    )]
    let provider = rustls::crypto::ring::default_provider();
    // An error only says that there is one already.
    let _ = provider.install_default();
}

/// A client that trusts whom the system trusts.
#[cfg(not(target_os = "android"))]
fn trusting() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
}

/// A client that trusts whom the system trusts. What usually finds that out needs Java code of
/// its own on Android, and all that it reads there is these files.
#[cfg(target_os = "android")]
fn trusting() -> reqwest::ClientBuilder {
    /// Where they are, the newest place first: since Android 14 they are updated by themselves.
    const PLACES: [&str; 2] = [
        "/apex/com.android.conscrypt/cacerts",
        "/system/etc/security/cacerts",
    ];

    let files = PLACES
        .iter()
        .find_map(|place| std::fs::read_dir(place).ok());
    let certificates = files.into_iter().flatten().filter_map(|file| {
        let text = std::fs::read(file.ok()?.path()).ok()?;
        reqwest::Certificate::from_pem(&text).ok()
    });
    reqwest::Client::builder().tls_certs_only(certificates)
}

/// What asks the server, over the certificates and the proxy of the system.
///
/// # Errors
///
/// If the system does not let it.
pub fn http_client() -> reqwest::Result<reqwest::Client> {
    prepare_encryption();
    trusting()
        // A server does not send clients elsewhere, and neither may anybody else: the
        // password and the session are for this one alone.
        .redirect(Policy::none())
        .user_agent(concat!("Veyvox/", env!("CARGO_PKG_VERSION")))
        .build()
}

/// Settings of a client for pictures from anywhere else. It has nothing to do with the one
/// for the server, so that no session can ever get to another place.
///
/// # Errors
///
/// Fails if the system has no source of random numbers or no certificates.
pub fn outside_client() -> reqwest::Result<reqwest::Client> {
    trusting()
        .redirect(Policy::limited(MOST_REDIRECTS))
        .referer(false)
        .user_agent(concat!("Veyvox/", env!("CARGO_PKG_VERSION")))
        .build()
}

/// A socket to the server.
pub type OpenSocket = WebSocketStream<Upgraded>;

/// Opens a socket at an address of the server with the same client as all requests, so
/// that it goes over the same proxy and trusts the same certificates.
///
/// # Errors
///
/// If the server cannot be reached, or there is no socket.
pub async fn open_socket(http: &reqwest::Client, address: url::Url) -> io::Result<OpenSocket> {
    let key = generate_key();
    let answer = http
        .get(address)
        .header(CONNECTION, "Upgrade")
        .header(UPGRADE, "websocket")
        .header(SEC_WEBSOCKET_VERSION, "13")
        .header(SEC_WEBSOCKET_KEY, &key)
        .send()
        .await
        .map_err(io::Error::other)?;

    let accepted = answer
        .headers()
        .get(SEC_WEBSOCKET_ACCEPT)
        .is_some_and(|value| *value == derive_accept_key(key.as_bytes()));
    if answer.status() != StatusCode::SWITCHING_PROTOCOLS || !accepted {
        let status = answer.status();
        return Err(io::Error::other(format!("{status} instead of a socket")));
    }
    let socket = answer.upgrade().await.map_err(io::Error::other)?;
    Ok(WebSocketStream::from_raw_socket(socket, Role::Client, None).await)
}

/// The open socket of an account.
pub(super) struct Stream(Box<OpenSocket>);

impl Stream {
    pub(super) async fn open(http: reqwest::Client, origin: Origin) -> io::Result<Self> {
        let socket = open_socket(&http, origin.at("/ws")).await?;
        Ok(Self(Box::new(socket)))
    }

    /// The next text. `None` once it is closed. Nothing is lost if it is not waited for to
    /// the end.
    pub(super) async fn next(&mut self) -> Option<String> {
        loop {
            match self.0.next().await?.ok()? {
                Message::Text(text) => return Some(text.as_str().to_owned()),
                Message::Close(frame) => {
                    tracing::info!(?frame, "the server closed the connection");
                    return None;
                }
                _ => {}
            }
        }
    }

    /// Whether it was taken.
    pub(super) async fn send(&mut self, text: String) -> bool {
        self.0.send(Message::text(text)).await.is_ok()
    }

    pub(super) async fn close(&mut self) {
        let _ = self.0.close().await;
    }
}
