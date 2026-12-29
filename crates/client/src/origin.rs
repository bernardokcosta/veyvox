use std::{fmt, str::FromStr};

use url::{Host, Url};

/// Where a server is: `https://example.com`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Origin(Url);

/// The text is not the address of a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("not the address of a server")]
pub struct NoOrigin;

impl Origin {
    /// The address of something the server has, such as `/api/users/@me`.
    ///
    /// The path never leads to another server, whatever is in it.
    #[must_use]
    pub fn at(&self, path: &str) -> Url {
        let (path, query) = match path.split_once('?') {
            Some((path, query)) => (path, Some(query)),
            None => (path, None),
        };
        let mut url = self.0.clone();
        url.set_path(path);
        url.set_query(query);
        url
    }

    /// Whether the server has what is at this address.
    pub(crate) fn has(&self, url: &Url) -> bool {
        self.0.origin() == url.origin()
    }

    /// Whether the connection to the server is not encrypted.
    #[must_use]
    pub fn is_plain(&self) -> bool {
        self.0.scheme() == "http"
    }

    /// Whether others can read on the way what is said to the server.
    #[must_use]
    pub fn is_exposed(&self) -> bool {
        self.is_plain() && !self.0.host().is_some_and(|host| is_this_computer(&host))
    }
}

impl fmt::Display for Origin {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.0.as_str().trim_end_matches('/'))
    }
}

impl FromStr for Origin {
    type Err = NoOrigin;

    /// Reads what somebody typed. Without `http://` or `https://` it is `https`, except
    /// for this computer, which has no certificate.
    fn from_str(text: &str) -> Result<Self, NoOrigin> {
        let text = text.trim();
        let typed = if text.contains("://") {
            Url::parse(text)
        } else {
            Url::parse(&format!("https://{text}"))
        };
        let mut url = typed.map_err(|_| NoOrigin)?;
        let has_scheme = matches!(url.scheme(), "http" | "https");
        if !has_scheme || !url.username().is_empty() || url.password().is_some() {
            return Err(NoOrigin);
        }
        if !text.contains("://") && url.host().is_some_and(|host| is_this_computer(&host)) {
            url.set_scheme("http").map_err(|()| NoOrigin)?;
        }

        url.set_path("");
        url.set_query(None);
        url.set_fragment(None);
        Ok(Self(url))
    }
}

fn is_this_computer(host: &Host<&str>) -> bool {
    match host {
        Host::Domain(name) => *name == "localhost" || name.ends_with(".localhost"),
        Host::Ipv4(address) => address.is_loopback(),
        Host::Ipv6(address) => address.is_loopback(),
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case("https://example.com", false)]
    #[case("http://localhost:3000", false)]
    #[case("http://[::1]:3000", false)]
    #[case("http://192.0.2.1", true)]
    #[case("http://localhost.example.com", true)]
    fn only_what_leaves_this_computer_unencrypted_is_exposed(
        #[case] address: &str,
        #[case] is_exposed: bool,
    ) {
        let origin: Origin = address.parse().unwrap();

        assert_eq!(origin.is_exposed(), is_exposed);
    }

    #[rstest]
    #[case("chat.example.com", "https://chat.example.com")]
    #[case(
        "  https://chat.example.com/channels/5?x=1#y ",
        "https://chat.example.com"
    )]
    #[case("http://192.0.2.1:3000", "http://192.0.2.1:3000")]
    #[case("192.0.2.1:3000", "https://192.0.2.1:3000")]
    #[case("localhost:3005", "http://localhost:3005")]
    #[case("127.0.0.1:3005", "http://127.0.0.1:3005")]
    #[case("[::1]:3005", "http://[::1]:3005")]
    #[case("https://localhost:3005", "https://localhost:3005")]
    fn reads_what_people_type(#[case] typed: &str, #[case] origin: &str) {
        assert_eq!(typed.parse::<Origin>().unwrap().to_string(), origin);
    }

    #[rstest]
    #[case("")]
    #[case("   ")]
    #[case("two words")]
    #[case("file:///etc/passwd")]
    #[case("ftp://example.com")]
    #[case("https://alice:secret@example.com")]
    fn refuses_what_is_no_server(#[case] typed: &str) {
        assert_eq!(typed.parse::<Origin>(), Err(NoOrigin));
    }

    #[rstest]
    #[case("/api/a?x=1&y=2", "https://example.com/api/a?x=1&y=2")]
    #[case("//evil.example/x", "https://example.com//evil.example/x")]
    #[case("https://evil.example/x", "https://example.com/https://evil.example/x")]
    fn a_path_stays_on_the_server(#[case] path: &str, #[case] url: &str) {
        let origin: Origin = "example.com".parse().unwrap();

        assert_eq!(origin.at(path).as_str(), url);
    }
}
