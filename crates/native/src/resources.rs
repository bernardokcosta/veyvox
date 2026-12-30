//! Fonts, icons and pictures: those of the app from the program itself, and the others from
//! the server.

use std::sync::Arc;

use anyhow::Context;
use blitz_shell::DataUriNetProvider;
use blitz_traits::net::{Bytes, NetHandler, NetProvider, Request, Url};
use bytes::BytesMut;
use parking_lot::RwLock;
use reqwest::Client;
use veyvox_client::Origin;

/// What addresses without a server begin with.
pub const BASE: &str = "veyvox://app/";
const SCHEME: &str = "veyvox";
/// Whatever the server serves is below this.
const SERVED: &str = "/api/";
/// Larger pictures are not shown.
const MOST_BYTES: usize = 32 * 1024 * 1024;

macro_rules! packed {
    ($($path:literal),* $(,)?) => {
        /// The files that are part of the program.
        const PACKED: &[(&str, &[u8])] = &[
            $(($path, include_bytes!(concat!("../../../packages/web/public", $path)))),*
        ];
    };
}

packed![
    "/fonts/DMSans-Variable-Italic.woff2",
    "/fonts/DMSans-Variable.woff2",
    "/fonts/InterVariable-Italic.woff2",
    "/fonts/InterVariable.woff2",
    "/icons/logo-mark.png",
];

/// Gets everything the window shows that is not text.
#[derive(Clone)]
pub struct Resources {
    http: Client,
    /// For pictures of others. It knows no session.
    outside: Client,
    server: Arc<RwLock<Option<Origin>>>,
}

/// Where a picture is, and who asks for it.
#[derive(Debug, PartialEq, Eq)]
enum Source {
    Server(Url),
    Outside(Url),
}

impl Resources {
    /// `outside` is for pictures of others, and must not know the session.
    #[must_use]
    pub fn new(http: Client, outside: Client) -> Self {
        Self {
            http,
            outside,
            server: Arc::default(),
        }
    }

    /// Pictures come from this server from now on.
    pub fn come_from(&self, server: Origin) {
        *self.server.write() = Some(server);
    }

    /// The server, once there is one.
    #[must_use]
    pub fn server(&self) -> Option<Origin> {
        self.server.read().clone()
    }

    /// Where a picture is. Those of the server are named without it. Messages show pictures
    /// of any page, as in a browser.
    fn source(&self, url: &Url) -> Option<Source> {
        if matches!(url.scheme(), "https" | "http") {
            return Some(Source::Outside(url.clone()));
        }
        let is_served = url.scheme() == SCHEME && url.path().starts_with(SERVED);
        let server = self.server.read();
        let server = server.as_ref().filter(|_| is_served)?;
        let query = url.query().map(|query| format!("?{query}"));
        let path = format!("{}{}", url.path(), query.unwrap_or_default());
        Some(Source::Server(server.at(&path)))
    }

    /// The bytes of a picture that somebody sees.
    ///
    /// # Errors
    ///
    /// It is nowhere, or cannot be had now.
    pub async fn picture(&self, address: &str) -> anyhow::Result<Bytes> {
        let url = Url::parse(BASE)?.join(address)?;
        let source = self.source(&url).context("nothing is there")?;
        self.get(source).await
    }

    async fn get(&self, source: Source) -> anyhow::Result<Bytes> {
        match source {
            Source::Server(address) => download(&self.http, address).await,
            Source::Outside(address) => download(&self.outside, address).await,
        }
    }
}

impl NetProvider for Resources {
    fn fetch(&self, id: usize, request: Request, handler: Box<dyn NetHandler>) {
        let url = request.url.clone();
        if url.scheme() == "data" {
            DataUriNetProvider::new(None).fetch(id, request, handler);
            return;
        }
        if url.scheme() == SCHEME
            && let Some((_, file)) = PACKED.iter().find(|(path, _)| *path == url.path())
        {
            handler.bytes(url.into(), Bytes::from_static(file));
            return;
        }
        let Some(source) = self.source(&url) else {
            tracing::warn!(%url, "nothing is there");
            handler.error(url.into(), "nothing is there".to_owned());
            return;
        };

        let resources = self.clone();
        tokio::spawn(async move {
            match resources.get(source).await {
                Ok(file) => handler.bytes(url.into(), file),
                Err(error) => {
                    tracing::debug!(%url, %error, "a picture did not arrive");
                    handler.error(url.into(), error.to_string());
                }
            }
        });
    }
}

async fn download(http: &Client, address: Url) -> anyhow::Result<Bytes> {
    let mut answer = http.get(address).send().await?.error_for_status()?;
    let mut file = BytesMut::new();
    while let Some(part) = answer.chunk().await? {
        anyhow::ensure!(file.len() + part.len() <= MOST_BYTES, "it is too large");
        file.extend_from_slice(&part);
    }
    Ok(file.freeze())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn resources() -> Resources {
        let http = veyvox_client::link::http_client().unwrap();
        Resources::new(http.clone(), http)
    }

    fn source(resources: &Resources, url: &str) -> Option<Source> {
        resources.source(&url.parse().unwrap())
    }

    #[test]
    fn pictures_come_from_the_server_that_is_open() {
        let resources = resources();
        let picture = "veyvox://app/api/uploads/a.webp?width=80";
        assert_eq!(source(&resources, picture), None);

        resources.come_from("https://chat.example.com".parse().unwrap());
        let there = "https://chat.example.com/api/uploads/a.webp?width=80";
        assert_eq!(
            source(&resources, picture),
            Some(Source::Server(there.parse().unwrap()))
        );
    }

    #[test]
    fn pictures_of_others_are_asked_for_without_the_session() {
        let resources = resources();
        resources.come_from("https://chat.example.com".parse().unwrap());

        for url in [
            "https://example.org/a.png",
            "https://chat.example.com/api/uploads/a.webp",
        ] {
            let expected = Source::Outside(url.parse().unwrap());
            assert_eq!(source(&resources, url), Some(expected));
        }
    }

    #[test]
    fn a_message_cannot_show_files_of_the_computer() {
        let resources = resources();
        resources.come_from("https://chat.example.com".parse().unwrap());

        for url in [
            "file:///etc/passwd",
            "veyvox://app/register",
            "ftp://example.org/a.png",
        ] {
            assert_eq!(source(&resources, url), None, "{url}");
        }
    }
}
