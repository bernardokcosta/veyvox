//! The links in a text and what can be said about them without asking anybody.

use url::Url;

use crate::stickers;

const YOUTUBE: &str = "https://www.youtube-nocookie.com";
const VIMEO: &str = "https://player.vimeo.com";
const SPOTIFY: &str = "https://open.spotify.com";
/// Where the players come from. The page of the client has to allow each.
pub const PLAYERS: [&str; 3] = [YOUTUBE, VIMEO, SPOTIFY];

/// Links of one message that get a preview.
const MAX_LINKS: usize = 5;

/// What a link leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Image,
    Audio,
    Video,
    Rich,
    Page,
}

impl Kind {
    pub(super) const fn as_str(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Audio => "audio",
            Self::Video => "video",
            Self::Rich => "rich",
            Self::Page => "generic",
        }
    }
}

/// A site whose player can be shown in a message. The web client allows these and no
/// others in frames.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Player {
    pub(super) kind: Kind,
    pub(super) provider: &'static str,
    /// The address of the player.
    pub(super) url: String,
    /// A picture of it that is there for sure, with its size.
    pub(super) picture: Option<(String, i64, i64)>,
}

/// The links of a message, each once.
pub(super) fn links_in(text: &str) -> Vec<&str> {
    const ENDS: [char; 11] = ['<', '>', '"', '{', '}', '|', '\\', '^', '`', '[', ']'];
    // A sticker is shown as one and not as a link to its picture.
    if stickers::asset_in(text).is_some() {
        return Vec::new();
    }

    let mut links = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("http") {
        rest = &rest[start..];
        let Some(scheme) = ["https://", "http://"]
            .into_iter()
            .find(|scheme| rest.starts_with(scheme))
        else {
            rest = &rest["http".len()..];
            continue;
        };

        let end = rest
            .find(|character: char| character.is_whitespace() || ENDS.contains(&character))
            .unwrap_or(rest.len());
        let (link, after) = rest.split_at(end);
        rest = after;
        if link.len() > scheme.len() && !links.contains(&link) {
            links.push(link);
        }
        if links.len() == MAX_LINKS {
            break;
        }
    }
    links
}

/// What the ending of a link says it leads to.
pub(super) fn media_kind(link: &str) -> Option<Kind> {
    let path = link.split('?').next().unwrap_or_default();
    let (_, ending) = path.rsplit_once('.')?;

    match ending.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "avif" => Some(Kind::Image),
        "mp3" | "ogg" | "wav" | "flac" | "opus" => Some(Kind::Audio),
        "mp4" | "webm" | "mov" => Some(Kind::Video),
        _ => None,
    }
}

/// The player for a link, if it leads to a site that has one.
pub(super) fn player(link: &str) -> Option<Player> {
    let url = Url::parse(link).ok()?;
    let host = url.host_str()?;
    let host = host.strip_prefix("www.").unwrap_or(host);
    let path: Vec<_> = url.path_segments()?.collect();

    match (host, path.as_slice()) {
        ("youtube.com" | "m.youtube.com", ["watch"]) => {
            let (_, id) = url.query_pairs().find(|(key, _)| key == "v")?;
            youtube(&id)
        }
        ("youtu.be", [id, ..])
        | ("youtube.com" | "m.youtube.com", ["shorts" | "embed" | "v", id, ..]) => youtube(id),
        ("vimeo.com", [id, ..]) => {
            let digits = id.len()
                - id.trim_start_matches(|digit: char| digit.is_ascii_digit())
                    .len();
            (digits > 0).then(|| Player {
                kind: Kind::Video,
                provider: "vimeo",
                url: format!("{VIMEO}/video/{}", &id[..digits]),
                picture: None,
            })
        }
        ("open.spotify.com", [kind @ ("track" | "album" | "playlist"), id, ..]) => is_name(id)
            .then(|| Player {
                kind: Kind::Rich,
                provider: "spotify",
                url: format!("{SPOTIFY}/embed/{kind}/{id}"),
                picture: None,
            }),
        _ => None,
    }
}

fn youtube(id: &str) -> Option<Player> {
    is_name(id).then(|| Player {
        kind: Kind::Video,
        provider: "youtube",
        url: format!("{YOUTUBE}/embed/{id}"),
        picture: Some((
            format!("https://img.youtube.com/vi/{id}/hqdefault.jpg"),
            480,
            360,
        )),
    })
}

/// Whether this can only be the name of something and not another part of an address.
fn is_name(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::none("👍 httpx://a http", &[])]
    #[case::in_a_text("see https://example.com/a, and <http://example.com/b>", &["https://example.com/a,", "http://example.com/b"])]
    #[case::each_once("https://a.example https://a.example", &["https://a.example"])]
    #[case::only_a_scheme("https:// http://", &[])]
    #[case::in_brackets("[text](https://a.example/x)", &["https://a.example/x)"])]
    fn links_are_found_in_a_text(#[case] text: &str, #[case] expected: &[&str]) {
        assert_eq!(links_in(text), expected);
    }

    #[test]
    fn only_the_first_five_links_count() {
        let text: Vec<_> = (0..9).map(|n| format!("https://{n}.example")).collect();

        assert_eq!(links_in(&text.join(" ")).len(), MAX_LINKS);
    }

    #[test]
    fn a_sticker_is_no_link_but_a_link_to_its_picture_is() {
        let url = format!(
            "https://chat.example.com/api/stickers/assets/{}.webp",
            "a".repeat(64)
        );

        assert_eq!(links_in(&format!("sticker:{url}")), [""; 0]);
        assert_eq!(links_in(&url), [url.as_str()]);
    }

    #[rstest]
    #[case("https://example.com/a.PNG?x=1.txt", Some(Kind::Image))]
    #[case("https://example.com/a.opus", Some(Kind::Audio))]
    #[case("https://example.com/a.mov", Some(Kind::Video))]
    #[case("https://example.com/a.html", None)]
    #[case("https://example.com/png", None)]
    fn an_ending_says_what_a_link_leads_to(#[case] link: &str, #[case] expected: Option<Kind>) {
        assert_eq!(media_kind(link), expected);
    }

    #[rstest]
    #[case(
        "https://www.youtube.com/watch?v=abc-_1&t=3",
        "https://www.youtube-nocookie.com/embed/abc-_1"
    )]
    #[case(
        "https://youtu.be/abc?si=x",
        "https://www.youtube-nocookie.com/embed/abc"
    )]
    #[case(
        "https://m.youtube.com/shorts/abc",
        "https://www.youtube-nocookie.com/embed/abc"
    )]
    #[case(
        "https://vimeo.com/123456/secret",
        "https://player.vimeo.com/video/123456"
    )]
    #[case(
        "https://open.spotify.com/track/abc?si=x",
        "https://open.spotify.com/embed/track/abc"
    )]
    fn a_known_site_has_a_player(#[case] link: &str, #[case] expected: &str) {
        assert_eq!(player(link).unwrap().url, expected);
    }

    #[rstest]
    #[case("https://youtube.com/watch")]
    #[case("https://youtube.com/watch?v=../../x")]
    #[case("https://youtube.com.example.com/watch?v=abc")]
    #[case("https://youtube.com/@alice")]
    #[case("https://vimeo.com/about")]
    #[case("https://open.spotify.com/user/alice")]
    fn anything_else_has_none(#[case] link: &str) {
        assert_eq!(player(link), None);
    }
}
