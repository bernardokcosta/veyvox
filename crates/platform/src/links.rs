//! Links into the app: `veyvox://join/…` and `veyvox://channel/…`.
//!
//! Every page and every program can open one, so only these two forms are read, and nothing
//! in them is trusted: they lead to a place in the app and do nothing by themselves.

use std::fmt;

use crate::identity::SCHEMES;

/// Where a link leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    /// The invite with this code. After an `@` may be the server that it is for.
    Join(String),
    /// A conversation, by its id.
    Channel(String),
}

impl Link {
    /// Reads a link. `None` for everything else.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        if text.contains(|it: char| it.is_control() || it == ' ' || it == '\\') {
            return None;
        }
        let (scheme, rest) = text.split_once("://")?;
        if !SCHEMES.iter().any(|it| it.eq_ignore_ascii_case(scheme)) {
            return None;
        }
        let (kind, rest) = rest.split_once('/')?;
        if kind.eq_ignore_ascii_case("join") {
            is_invite(rest).then(|| Self::Join(rest.to_owned()))
        } else if kind.eq_ignore_ascii_case("channel") {
            let (space, channel) = rest.split_once('/')?;
            let is_place = (space == "@me" || is_name(space)) && is_name(channel);
            is_place.then(|| Self::Channel(channel.to_owned()))
        } else {
            None
        }
    }

    /// The first link among what a program was started with.
    pub fn among<'a>(arguments: impl IntoIterator<Item = &'a str>) -> Option<Self> {
        arguments.into_iter().find_map(Self::read)
    }
}

impl fmt::Display for Link {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let scheme = SCHEMES[0];
        match self {
            Self::Join(code) => write!(formatter, "{scheme}://join/{code}"),
            Self::Channel(id) => write!(formatter, "{scheme}://channel/@me/{id}"),
        }
    }
}

/// `code`, or `code@example.com:3000`.
fn is_invite(text: &str) -> bool {
    match text.split_once('@') {
        None => is_name(text),
        Some((code, server)) => is_name(code) && is_server(server),
    }
}

fn is_name(text: &str) -> bool {
    let is_part = |it: char| it.is_ascii_alphanumeric() || it == '_' || it == '-';
    !text.is_empty() && text.chars().all(is_part)
}

fn is_server(text: &str) -> bool {
    let (host, port) = if text.starts_with('[') {
        let Some((host, port)) = text.split_once(']') else {
            return false;
        };
        let is_address = |it: char| it.is_ascii_hexdigit() || it == ':' || it == '.';
        let host = &host[1..];
        if host.is_empty() || !host.chars().all(is_address) {
            return false;
        }
        (host, port)
    } else {
        let end = text.find(':').unwrap_or(text.len());
        text.split_at(end)
    };
    let is_port = port.strip_prefix(':').is_some_and(|port| {
        (1..=5).contains(&port.len()) && port.chars().all(|it| it.is_ascii_digit())
    });
    let is_outside = |it: char| matches!(it, '/' | '?' | '#' | '@');
    !host.is_empty() && !host.contains(is_outside) && (port.is_empty() || is_port)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case("veyvox://join/a3f1", Link::Join("a3f1".to_owned()))]
    #[case("BACKSPACE://Join/a_-1", Link::Join("a_-1".to_owned()))]
    #[case("veyvox://join/a@example.com", Link::Join("a@example.com".to_owned()))]
    #[case("veyvox://join/a@example.com:3000", Link::Join("a@example.com:3000".to_owned()))]
    #[case("veyvox://join/a@[2001:db8::1]:3000", Link::Join("a@[2001:db8::1]:3000".to_owned()))]
    #[case("veyvox://channel/12/34", Link::Channel("34".to_owned()))]
    #[case("veyvox://channel/@me/34", Link::Channel("34".to_owned()))]
    fn a_link_leads_into_the_app(#[case] text: &str, #[case] link: Link) {
        assert_eq!(Link::read(text), Some(link.clone()));
        assert_eq!(Link::read(&link.to_string()), Some(link));
    }

    #[rstest]
    #[case::other_scheme("https://join/a")]
    #[case::other_place("veyvox://settings/a")]
    #[case::no_code("veyvox://join/")]
    #[case::a_path("veyvox://join/a/b")]
    #[case::a_question("veyvox://join/a?x=1")]
    #[case::a_hidden_path("veyvox://join/a%2f..")]
    #[case::no_server("veyvox://join/a@")]
    #[case::two_servers("veyvox://join/a@example.com@example.org")]
    #[case::wide_port("veyvox://join/a@example.com:123456")]
    #[case::open_address("veyvox://join/a@[2001:db8::1")]
    #[case::a_space("veyvox://join/a b")]
    #[case::a_line("veyvox://join/a\n--flag")]
    #[case::a_backslash("veyvox://join/a\\b")]
    #[case::half_a_place("veyvox://channel/12")]
    #[case::too_deep("veyvox://channel/12/34/56")]
    fn anything_else_is_no_link(#[case] text: &str) {
        assert_eq!(Link::read(text), None);
    }

    #[test]
    fn a_link_is_found_among_the_arguments() {
        let arguments = [
            "veyvox.exe",
            "--hidden",
            "veyvox://join/a",
            "veyvox://join/b",
        ];

        assert_eq!(Link::among(arguments), Some(Link::Join("a".to_owned())));
        assert_eq!(Link::among(["veyvox.exe", "--hidden"]), None);
    }
}
