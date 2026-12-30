//! The address of a track at a music service.
//!
//! Others can click it, so only services that are known are taken, and the address is put
//! together anew from the parts that matter: nothing that follows a person around stays.

use url::Url;

/// The address of a track without anything that is not needed. Nothing for what is no
/// track of a known service.
#[cfg_attr(
    all(windows, not(test)),
    expect(dead_code, reason = "Windows does not tell it")
)]
pub(crate) fn of_track(address: &str) -> Option<String> {
    let address = address.trim();
    if let Some(id) = address.strip_prefix("spotify:track:") {
        return is_word(id).then(|| format!("https://open.spotify.com/track/{id}"));
    }

    let address = Url::parse(address).ok()?;
    if !matches!(address.scheme(), "http" | "https") {
        return None;
    }

    let parts: Vec<_> = address
        .path()
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    let host = address.host_str()?;
    match host {
        "open.spotify.com" => {
            let id = after(&parts, "track").filter(|_| parts[0] == "track")?;
            is_word(id).then(|| format!("https://open.spotify.com/track/{id}"))
        }
        "music.apple.com" => {
            let page = whole_path(host, &parts)?;
            let track = value(&address, "i").filter(|track| is_number(track));
            Some(track.map_or(page.clone(), |track| format!("{page}?i={track}")))
        }
        "music.youtube.com" => {
            let video = value(&address, "v").filter(|video| is_id(video))?;
            Some(format!("https://music.youtube.com/watch?v={video}"))
        }
        "music.163.com" => {
            let song = value(&address, "id").or_else(|| value_in_fragment(&address, "id"))?;
            is_number(&song).then(|| format!("https://music.163.com/#/song?id={song}"))
        }
        "y.qq.com" => whole_path(host, &parts),
        "music.yandex.ru" | "music.yandex.com" | "music.yandex.by" | "music.yandex.kz"
        | "music.yandex.uz" => match parts.as_slice() {
            ["album", album, "track", track, ..] if is_number(album) && is_number(track) => {
                Some(format!("https://{host}/album/{album}/track/{track}"))
            }
            _ => None,
        },
        _ => of_subdomain(host, &parts),
    }
}

/// Services where artists or countries have a name before that of the service.
fn of_subdomain(host: &str, parts: &[&str]) -> Option<String> {
    let is_at = |service: &str| {
        host.strip_suffix(service)
            .is_some_and(|before| before.is_empty() || before.ends_with('.'))
    };

    if is_at("tidal.com") {
        let track = after(parts, "track").filter(|track| is_number(track))?;
        Some(format!("https://tidal.com/track/{track}"))
    } else if is_at("deezer.com") {
        let track = after(parts, "track").filter(|track| is_number(track))?;
        Some(format!("https://www.deezer.com/track/{track}"))
    } else if let Some(artist) = host.strip_suffix(".bandcamp.com") {
        match parts {
            ["track", track, ..] if is_id(artist) && is_name(track) => {
                Some(format!("https://{artist}.bandcamp.com/track/{track}"))
            }
            _ => None,
        }
    } else if is_at("soundcloud.com") {
        match parts {
            [user, track, ..] if is_name(user) && is_name(track) => {
                Some(format!("https://soundcloud.com/{user}/{track}"))
            }
            _ => None,
        }
    } else {
        None
    }
}

fn whole_path(host: &str, parts: &[&str]) -> Option<String> {
    let is_page = !parts.is_empty() && parts.iter().all(|part| is_name(part));
    is_page.then(|| format!("https://{host}/{}", parts.join("/")))
}

fn after<'a>(parts: &[&'a str], name: &str) -> Option<&'a str> {
    let at = parts.iter().position(|part| *part == name)?;
    parts.get(at + 1).copied()
}

fn value(address: &Url, name: &str) -> Option<String> {
    let mut values = address.query_pairs();
    values.find_map(|(known, value)| (known == name).then(|| value.into_owned()))
}

/// Some services have their addresses after a `#`.
fn value_in_fragment(address: &Url, name: &str) -> Option<String> {
    let (_, values) = address.fragment()?.split_once('?')?;
    let mut values = url::form_urlencoded::parse(values.as_bytes());
    values.find_map(|(known, value)| (known == name).then(|| value.into_owned()))
}

fn is_made_of(text: &str, also: &[u8]) -> bool {
    let mut letters = text.bytes();
    !text.is_empty()
        && letters.all(|letter| letter.is_ascii_alphanumeric() || also.contains(&letter))
}

fn is_word(text: &str) -> bool {
    is_made_of(text, b"")
}

fn is_id(text: &str) -> bool {
    is_made_of(text, b"_-")
}

fn is_name(text: &str) -> bool {
    is_made_of(text, b"._~%-")
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|letter| letter.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case(
        "spotify:track:4cOdK2wGLETKBW3PvgPWqT",
        "https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT"
    )]
    #[case(
        "https://open.spotify.com/track/4cOdK2wGLET?si=abc123xyz",
        "https://open.spotify.com/track/4cOdK2wGLET"
    )]
    #[case(
        "https://music.163.com/#/song?id=186016&userid=999",
        "https://music.163.com/#/song?id=186016"
    )]
    #[case(
        "https://music.163.com/song?id=186016",
        "https://music.163.com/#/song?id=186016"
    )]
    #[case(
        "https://music.apple.com/us/album/easy-on-me/1590035691?i=1590036033&extra=123",
        "https://music.apple.com/us/album/easy-on-me/1590035691?i=1590036033"
    )]
    #[case(
        "https://music.apple.com/us/album/x/1?i=12abc",
        "https://music.apple.com/us/album/x/1"
    )]
    #[case(
        "https://music.youtube.com/watch?v=dQw4w9WgXcQ&si=abc",
        "https://music.youtube.com/watch?v=dQw4w9WgXcQ"
    )]
    #[case(
        "https://music.yandex.ru/album/123/track/456?utm=1",
        "https://music.yandex.ru/album/123/track/456"
    )]
    #[case(
        "https://y.qq.com/n/ryqq/songDetail/0039MnYb0",
        "https://y.qq.com/n/ryqq/songDetail/0039MnYb0"
    )]
    #[case(
        "https://artist.bandcamp.com/track/some-song?from=x",
        "https://artist.bandcamp.com/track/some-song"
    )]
    #[case(
        "https://soundcloud.com/user/track?si=1",
        "https://soundcloud.com/user/track"
    )]
    #[case(
        "https://listen.tidal.com/browse/track/123",
        "https://tidal.com/track/123"
    )]
    #[case(
        "https://www.deezer.com/en/track/789",
        "https://www.deezer.com/track/789"
    )]
    fn only_what_leads_to_the_track_is_kept(#[case] address: &str, #[case] expected: &str) {
        assert_eq!(of_track(address).as_deref(), Some(expected));
    }

    #[rstest]
    #[case::other_pages("https://example.com/watch?v=1")]
    #[case::no_track("https://open.spotify.com/user/alice")]
    #[case::alike("https://music.apple.com.example.com/us/album/x/1?i=2")]
    #[case::alike("https://exampleapple.com/us/album/x/1")]
    #[case::alike("https://x.apple.com/us/album/x/1")]
    #[case::alike("https://notspotify.com/track/abc")]
    #[case::alike("https://nottidal.com/track/1")]
    #[case::alike("https://open.spotify.com.example.com/track/abc")]
    #[case::alike("https://qq.com.example.com/n/ryqq/songDetail/1")]
    #[case::alike("https://music.yandex.example.com/album/1/track/2")]
    #[case::alike("https://example.com/.bandcamp.com/track/x")]
    #[case::alike("https://music.163.com.example.com/#/song?id=1")]
    #[case::script("javascript:alert(1)")]
    #[case::file("file:///etc/passwd")]
    #[case::code_in_it("https://music.youtube.com/watch?v=a\"onmouseover=\"x")]
    #[case::no_number("https://music.163.com/#/song?id=abc")]
    #[case::code_in_an_uri("spotify:track:a/../b")]
    #[case::nothing("")]
    fn everything_else_is_left_out(#[case] address: &str) {
        assert_eq!(of_track(address), None);
    }
}
