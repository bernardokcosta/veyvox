use url::Url;

use crate::Origin;

/// What somebody typed or opened leads into no space of this server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NoInvite {
    /// Nothing was typed.
    #[error("nothing there")]
    Empty,
    /// No address, or the one of another server.
    #[error("not a link of this server")]
    Link,
    /// An address, but of something else.
    #[error("a link to something else")]
    Path,
    /// `code@example.com` without one of its parts.
    #[error("no code or no server")]
    Halves,
    /// What is behind the `@` is no server.
    #[error("no server")]
    Domain,
}

/// Reads the code out of what somebody typed: the code itself, `code@example.com`, or the
/// link of an invite.
///
/// One of another server is refused: its code could be the one of something else here.
///
/// # Errors
///
/// [`NoInvite`] says what is wrong with it.
pub fn read_invite(typed: &str, here: &Origin) -> Result<String, NoInvite> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Err(NoInvite::Empty);
    }
    let lower = typed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        let url = Url::parse(typed).map_err(|_| NoInvite::Link)?;
        let code = code_in(&url).ok_or(NoInvite::Path)?;
        return if here.has(&url) {
            Ok(code.to_owned())
        } else {
            Err(NoInvite::Link)
        };
    }
    if typed.contains(' ') {
        return Ok(typed.to_owned());
    }
    let Some((code, domain)) = typed.split_once('@') else {
        return Ok(typed.to_owned());
    };
    if code.is_empty() || domain.is_empty() {
        return Err(NoInvite::Halves);
    }
    let url = Url::parse(&format!("https://{domain}")).map_err(|_| NoInvite::Domain)?;
    if here.has(&url) {
        Ok(code.to_owned())
    } else {
        Err(NoInvite::Link)
    }
}

/// The code of an invite to a space of this server, if the link is one.
#[must_use]
pub fn invite_link(link: &str, here: &Origin) -> Option<String> {
    let url = Url::parse(link).ok().filter(|url| here.has(url))?;
    code_in(&url).map(ToOwned::to_owned)
}

fn code_in(url: &Url) -> Option<&str> {
    let code = url.path().strip_prefix("/join/")?;
    (!code.is_empty() && !code.contains('/')).then_some(code)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn here() -> Origin {
        "https://example.com".parse().unwrap()
    }

    #[rstest]
    #[case("a3f1b2c4")]
    #[case("  a3f1b2c4 ")]
    #[case("a3f1b2c4@example.com")]
    #[case("https://example.com/join/a3f1b2c4")]
    #[case("HTTPS://EXAMPLE.COM/join/a3f1b2c4?from=mail")]
    #[case("https://example.com:443/join/a3f1b2c4")]
    fn a_code_and_a_link_say_the_same(#[case] typed: &str) {
        assert_eq!(read_invite(typed, &here()), Ok("a3f1b2c4".to_owned()));
    }

    #[rstest]
    #[case("", NoInvite::Empty)]
    #[case("   ", NoInvite::Empty)]
    #[case("https://", NoInvite::Link)]
    #[case("https://example.com/channels/1", NoInvite::Path)]
    #[case("https://example.com/join/", NoInvite::Path)]
    #[case("https://example.com/join/a/b", NoInvite::Path)]
    #[case("@example.com", NoInvite::Halves)]
    #[case("a3f1b2c4@", NoInvite::Halves)]
    #[case("a3f1b2c4@:::", NoInvite::Domain)]
    #[case("a3f1b2c4@example.org", NoInvite::Link)]
    #[case("https://example.org/join/a3f1b2c4", NoInvite::Link)]
    #[case("http://example.com/join/a3f1b2c4", NoInvite::Link)]
    fn anything_else_is_refused(#[case] typed: &str, #[case] reason: NoInvite) {
        assert_eq!(read_invite(typed, &here()), Err(reason));
    }

    #[rstest]
    #[case("https://example.com/join/a3f1b2c4", Some("a3f1b2c4"))]
    #[case("https://example.org/join/a3f1b2c4", None)]
    #[case("https://example.com/channels/1", None)]
    #[case("a3f1b2c4", None)]
    fn only_links_of_this_server_open_here(#[case] link: &str, #[case] code: Option<&str>) {
        assert_eq!(invite_link(link, &here()).as_deref(), code);
    }
}
