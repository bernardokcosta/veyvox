//! Requests to servers somebody else chose, such as the ones links lead to.
//!
//! Such a request could be meant for a machine only this server can reach. So every
//! address is looked at before it is connected to, and it is the address that was
//! looked at that is connected to: a name that means another machine a moment later
//! changes nothing. Redirects are followed here, one checked step at a time.

mod addresses;

use std::{
    net::{IpAddr, SocketAddr},
    sync::Once,
};

use bytes::Bytes;
use reqwest::{
    Client, Response, StatusCode,
    dns::{Addrs, Name, Resolve, Resolving},
    header::{
        ACCEPT, CONTENT_TYPE, ETAG, HeaderMap, HeaderName, HeaderValue, IF_NONE_MATCH, LOCATION,
        RANGE, USER_AGENT,
    },
    redirect::Policy,
};
use url::{Host, Url};

/// How often a server may send us on.
const MAX_REDIRECTS: usize = 5;
const NAME: HeaderValue = HeaderValue::from_static("VeyvoxBot/1.0");

/// Why there is no answer. The text is for the log.
#[derive(Debug, thiserror::Error)]
pub(crate) enum Unreachable {
    #[error("not an address of the web")]
    NoWebAddress,
    #[error("not an address of the public network")]
    NotPublic,
    #[error("sent on too often")]
    TooManyRedirects,
    #[error("there is no client for requests")]
    NoClient,
    #[error(transparent)]
    Request(#[from] reqwest::Error),
}

/// Which machines may be asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reach {
    /// Those of the public network.
    Public,
    /// This one too. Only for tests.
    ThisMachineToo,
}

impl Reach {
    fn allows(self, address: IpAddr) -> bool {
        addresses::is_public(address) || (self == Self::ThisMachineToo && address.is_loopback())
    }
}

/// What to ask for.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Wish<'a> {
    /// The types that are of use.
    pub(crate) accept: Option<&'static str>,
    /// Only so many bytes from the start. Servers may send all of it anyway.
    pub(crate) first: Option<usize>,
    /// The mark of what is known already. If it is still that, the status is 304.
    pub(crate) known: Option<&'a str>,
}

/// Asks other servers.
pub(crate) struct Outbound {
    client: Option<Client>,
    reach: Reach,
}

/// Looks names up, and refuses the ones that mean a machine that must not be asked.
struct CheckedNames(Reach);

impl Resolve for CheckedNames {
    fn resolve(&self, name: Name) -> Resolving {
        let reach = self.0;
        Box::pin(async move {
            let found = look_up(reach, name.as_str()).await?;
            Ok(Box::new(found.into_iter()) as Addrs)
        })
    }
}

async fn look_up(
    reach: Reach,
    name: &str,
) -> Result<Vec<SocketAddr>, Box<dyn std::error::Error + Send + Sync>> {
    let found: Vec<_> = tokio::net::lookup_host((name, 0)).await?.collect();

    // One private address among public ones is an attempt.
    if found.iter().all(|address| reach.allows(address.ip())) {
        Ok(found)
    } else {
        Err(Unreachable::NotPublic.into())
    }
}

impl Outbound {
    pub(crate) fn new(reach: Reach) -> Self {
        static PROVIDER: Once = Once::new();
        PROVIDER.call_once(|| {
            #[expect(
                deprecated,
                reason = "the other provider is a C library that needs a C toolchain to build"
            )]
            let provider = rustls::crypto::ring::default_provider();
            // An error only says that there is one already.
            let _ = provider.install_default();
        });

        // Nothing is kept open: who is asked changes with every link.
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .pool_max_idle_per_host(0)
            .dns_resolver(CheckedNames(reach))
            .build()
            .inspect_err(|error| {
                tracing::error!(%error, "links have no previews: requests cannot be made");
            });
        Self {
            client: client.ok(),
            reach,
        }
    }

    /// Asks for `address` and follows where it leads. How long that may take is up to
    /// the caller.
    ///
    /// # Errors
    ///
    /// Fails if there is no answer, or if the way leads to a machine that must not be
    /// asked.
    pub(crate) async fn get(&self, address: &str, wish: Wish<'_>) -> Result<Answer, Unreachable> {
        let client = self.client.as_ref().ok_or(Unreachable::NoClient)?;
        let mut url = Url::parse(address).map_err(|_| Unreachable::NoWebAddress)?;

        for _ in 0..=MAX_REDIRECTS {
            self.check(&url)?;
            let mut request = client.get(url.clone()).header(USER_AGENT, NAME);
            if let Some(accept) = wish.accept {
                request = request.header(ACCEPT, accept);
            }
            if let Some(first) = wish.first {
                request = request.header(RANGE, format!("bytes=0-{}", first.saturating_sub(1)));
            }
            if let Some(known) = wish.known {
                request = request.header(IF_NONE_MATCH, known);
            }

            let response = request.send().await?;
            let Some(next) = redirect(&response) else {
                return Ok(Answer(response));
            };
            url = url.join(&next).map_err(|_| Unreachable::NoWebAddress)?;
        }
        Err(Unreachable::TooManyRedirects)
    }

    /// Sends something to `address` and returns the status of the answer, whatever it
    /// is. A redirect is not followed. How long that may take is up to the caller.
    ///
    /// # Errors
    ///
    /// Fails if there is no answer, or if the address must not be asked.
    pub(crate) async fn post(
        &self,
        address: Url,
        headers: HeaderMap,
        body: Vec<u8>,
    ) -> Result<u16, Unreachable> {
        let client = self.client.as_ref().ok_or(Unreachable::NoClient)?;
        self.check(&address)?;

        let request = client.post(address).headers(headers).body(body);
        // Who asked may have to keep the address to themselves.
        let response = request.send().await.map_err(reqwest::Error::without_url)?;
        Ok(response.status().as_u16())
    }

    /// Whether an address leads to a machine that may be asked, for one that is stored
    /// and asked later. It is looked at again then.
    pub(crate) async fn can_reach(&self, address: &Url) -> bool {
        if self.check(address).is_err() {
            return false;
        }
        match address.host() {
            Some(Host::Domain(name)) => look_up(self.reach, name)
                .await
                .is_ok_and(|found| !found.is_empty()),
            _ => true,
        }
    }

    /// Whether it asks this machine, which has no certificate. Only in tests.
    pub(crate) fn reaches_this_machine(&self) -> bool {
        self.reach == Reach::ThisMachineToo
    }

    /// What can be said before a name is looked up.
    fn check(&self, url: &Url) -> Result<(), Unreachable> {
        let is_plain = matches!(url.scheme(), "http" | "https")
            && url.username().is_empty()
            && url.password().is_none();
        if !is_plain {
            return Err(Unreachable::NoWebAddress);
        }

        let address: IpAddr = match url.host() {
            Some(Host::Ipv4(address)) => address.into(),
            Some(Host::Ipv6(address)) => address.into(),
            Some(Host::Domain(_)) => return Ok(()),
            None => return Err(Unreachable::NoWebAddress),
        };
        if self.reach.allows(address) {
            Ok(())
        } else {
            Err(Unreachable::NotPublic)
        }
    }
}

/// Where a server sends us on.
fn redirect(response: &Response) -> Option<String> {
    let is_redirect = matches!(
        response.status(),
        StatusCode::MOVED_PERMANENTLY
            | StatusCode::FOUND
            | StatusCode::SEE_OTHER
            | StatusCode::TEMPORARY_REDIRECT
            | StatusCode::PERMANENT_REDIRECT
    );
    let location = response.headers().get(LOCATION)?.to_str().ok()?;
    is_redirect.then(|| location.to_owned())
}

/// What a server said. Its body is still to be read.
pub(crate) struct Answer(Response);

impl Answer {
    /// Whether there is what was asked for.
    pub(crate) fn is_success(&self) -> bool {
        self.0.status().is_success()
    }

    pub(crate) fn status(&self) -> u16 {
        self.0.status().as_u16()
    }

    /// Where it came from in the end.
    pub(crate) fn url(&self) -> &Url {
        self.0.url()
    }

    /// The type it says the body has.
    pub(crate) fn content_type(&self) -> &str {
        self.header(&CONTENT_TYPE).unwrap_or_default()
    }

    /// The mark of this version of it, for [`Wish::known`] the next time.
    pub(crate) fn mark(&self) -> Option<&str> {
        self.header(&ETAG)
    }

    fn header(&self, name: &HeaderName) -> Option<&str> {
        self.0.headers().get(name)?.to_str().ok()
    }

    /// The whole body, unpacked. `None` if it is longer than `most` or breaks off.
    pub(crate) async fn body(self, most: usize) -> Option<Vec<u8>> {
        if self.0.content_length() > u64::try_from(most).ok() {
            return None;
        }
        let (body, is_whole) = self.read(most).await?;
        is_whole.then_some(body)
    }

    /// The body up to `most` bytes.
    pub(crate) async fn start_of_body(self, most: usize) -> Option<Vec<u8>> {
        self.read(most).await.map(|(body, _)| body)
    }

    /// At most `most` bytes, and whether that is all.
    async fn read(mut self, most: usize) -> Option<(Vec<u8>, bool)> {
        let mut body = Vec::new();
        while let Some(chunk) = self.chunk().await? {
            let room = most - body.len();
            body.extend(chunk.iter().take(room));
            if chunk.len() > room {
                return Some((body, false));
            }
        }
        Some((body, true))
    }

    /// The next piece of the body, or `None` after the last one. Nothing at all if it breaks
    /// off.
    pub(crate) async fn chunk(&mut self) -> Option<Option<Bytes>> {
        self.0.chunk().await.ok()
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use tokio::{
        io::{AsyncReadExt as _, AsyncWriteExt as _},
        net::TcpListener,
    };

    use super::*;

    /// A server that gives every request the same answer. Returns its address and how
    /// often it was asked.
    async fn server(answer: impl Fn(&str) -> String + Send + 'static) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut request = vec![0; 4096];
                let length = stream.read(&mut request).await.unwrap();
                let answer = answer(&String::from_utf8_lossy(&request[..length]));
                stream.write_all(answer.as_bytes()).await.unwrap();
            }
        });
        address
    }

    fn text(body: &str) -> String {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[rstest]
    #[case::this_machine("http://127.0.0.1/")]
    #[case::written_as_a_number("http://2130706433/")]
    #[case::written_short("http://127.1/")]
    #[case::six("http://[::1]/")]
    #[case::mapped("http://[::ffff:127.0.0.1]/")]
    #[case::metadata("http://169.254.169.254/latest/meta-data")]
    #[tokio::test]
    async fn an_address_of_the_own_network_is_not_asked(#[case] address: &str) {
        let refused = Outbound::new(Reach::Public)
            .get(address, Wish::default())
            .await;

        assert!(matches!(refused, Err(Unreachable::NotPublic)));
    }

    #[tokio::test]
    async fn a_name_that_means_this_machine_is_not_asked() {
        let address = server(|_| text("a secret")).await;
        let url = format!("http://localhost:{}/", address.port());

        assert!(
            Outbound::new(Reach::Public)
                .get(&url, Wish::default())
                .await
                .is_err()
        );
        assert!(
            Outbound::new(Reach::ThisMachineToo)
                .get(&url, Wish::default())
                .await
                .is_ok()
        );
    }

    #[rstest]
    #[case("ftp://example.com/")]
    #[case("file:///etc/passwd")]
    #[case("http://alice:secret@example.com/")]
    #[case("example.com")]
    #[tokio::test]
    async fn only_plain_web_addresses_are_asked(#[case] address: &str) {
        let refused = Outbound::new(Reach::Public)
            .get(address, Wish::default())
            .await;

        assert!(matches!(refused, Err(Unreachable::NoWebAddress)));
    }

    #[tokio::test]
    async fn a_redirect_is_followed_and_checked_like_the_first_address() {
        let address = server(|request| {
            let to = if request.starts_with("GET /start ") {
                "/end"
            } else if request.starts_with("GET /away ") {
                "http://10.0.0.1/"
            } else if request.starts_with("GET /round ") {
                "/round"
            } else {
                return text("here");
            };
            format!("HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
        })
        .await;
        let outbound = Outbound::new(Reach::ThisMachineToo);
        let get = |path: &'static str| {
            let url = format!("http://{address}{path}");
            let outbound = &outbound;
            async move { outbound.get(&url, Wish::default()).await }
        };

        let answer = get("/start").await.unwrap();
        assert_eq!(answer.url().path(), "/end");
        assert_eq!(answer.body(10).await.unwrap(), b"here");
        assert!(matches!(get("/away").await, Err(Unreachable::NotPublic)));
        assert!(matches!(
            get("/round").await,
            Err(Unreachable::TooManyRedirects)
        ));
    }

    #[tokio::test]
    async fn what_is_sent_goes_to_no_machine_of_the_own_network_and_is_not_sent_on() {
        let address = server(|request| {
            assert!(request.starts_with("POST /x ") && request.ends_with("\r\n\r\nhi"));
            "HTTP/1.1 302 Found\r\nLocation: /y\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .to_owned()
        })
        .await;
        let url = |host: &str| Url::parse(&format!("http://{host}:{}/x", address.port())).unwrap();
        let send = |reach, host: &str| {
            let url = url(host);
            async move {
                let outbound = Outbound::new(reach);
                outbound
                    .post(url, HeaderMap::new(), b"hi".to_vec())
                    .await
                    .ok()
            }
        };

        for host in ["127.0.0.1", "localhost"] {
            assert_eq!(send(Reach::Public, host).await, None);
            assert!(!Outbound::new(Reach::Public).can_reach(&url(host)).await);
            assert!(
                Outbound::new(Reach::ThisMachineToo)
                    .can_reach(&url(host))
                    .await
            );
        }
        assert_eq!(send(Reach::ThisMachineToo, "127.0.0.1").await, Some(302));
    }

    #[tokio::test]
    async fn a_body_is_read_up_to_its_limit() {
        let address = server(|_| text("0123456789")).await;
        let outbound = Outbound::new(Reach::ThisMachineToo);
        let url = format!("http://{address}/");
        let get = || async { outbound.get(&url, Wish::default()).await.unwrap() };

        assert_eq!(get().await.body(10).await.unwrap(), b"0123456789");
        assert_eq!(get().await.body(9).await, None);
        assert_eq!(get().await.start_of_body(4).await.unwrap(), b"0123");
    }

    #[tokio::test]
    async fn a_wish_goes_along_with_the_request() {
        let address = server(text_of_request).await;
        let wish = Wish {
            accept: Some("image/*"),
            first: Some(100),
            known: Some("\"7\""),
        };

        let answer = Outbound::new(Reach::ThisMachineToo)
            .get(&format!("http://{address}/"), wish)
            .await
            .unwrap();

        let request = String::from_utf8(answer.body(4096).await.unwrap())
            .unwrap()
            .to_lowercase();
        assert!(request.contains("range: bytes=0-99\r\n"));
        assert!(request.contains("accept: image/*\r\n"));
        assert!(request.contains("if-none-match: \"7\"\r\n"));
    }

    fn text_of_request(request: &str) -> String {
        text(request)
    }
}
