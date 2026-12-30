//! What is around a page of others: the frame it is in, and the scripts beside it.

use crate::{
    engine::{PageSource, PlayerKind},
    fence::Fence,
};

/// Hands on what a game says and is told, plays its sounds, and connects its players
/// directly. A page has it once and makes a `Bridge` for a game.
pub const SCRIPT: &str = concat!(
    include_str!("page/links.js"),
    include_str!("page/sounds.js"),
    include_str!("page/bridge.js"),
);

/// The attributes of the `iframe` with the page of others: what it may do there.
/// `has_windows` says whether a film can go on in a small window of its own.
#[must_use]
pub fn attributes(
    source: &PageSource,
    fence: &Fence,
    has_windows: bool,
) -> Vec<(&'static str, String)> {
    let (title, mut allowed, others) = match source {
        // Never `allow-same-origin`: a game comes from the server itself, and would reach the
        // account.
        PageSource::Game(game) => (
            &game.title,
            "autoplay; fullscreen; gamepad".to_owned(),
            &[("sandbox", "allow-scripts allow-pointer-lock")][..],
        ),
        PageSource::Player(player) => match player.kind {
            PlayerKind::Video => (
                &player.title,
                "accelerometer; autoplay; clipboard-write; encrypted-media; fullscreen; \
                 gyroscope; web-share"
                    .to_owned(),
                &[][..],
            ),
            PlayerKind::Rich => (
                &player.title,
                "autoplay; clipboard-write; encrypted-media; fullscreen".to_owned(),
                &[
                    ("sandbox", "allow-scripts allow-same-origin allow-popups"),
                    ("referrerpolicy", "no-referrer"),
                ][..],
            ),
        },
    };
    if has_windows && matches!(source, PageSource::Player(_)) {
        allowed.push_str("; picture-in-picture");
    }
    let mut attributes: Vec<_> = others
        .iter()
        .map(|(name, value)| (*name, (*value).to_owned()))
        .collect();
    attributes.push(("allow", allowed));
    attributes.push(("title", title.clone()));
    // Last: from here on the page is loaded.
    attributes.push(("src", fence.guest().to_owned()));
    attributes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{bridge::tests::page, engine::PlayerPage};

    fn of(source: &PageSource, has_windows: bool) -> Vec<(&'static str, String)> {
        attributes(source, &Fence::around(source).unwrap(), has_windows)
    }

    fn value<'a>(attributes: &'a [(&str, String)], name: &str) -> &'a str {
        let found = attributes.iter().find(|(it, _)| *it == name);
        found.map_or("", |(_, value)| value)
    }

    #[test]
    fn a_game_never_counts_as_a_part_of_the_server() {
        let game = of(&PageSource::Game(Box::new(page())), true);

        assert_eq!(value(&game, "sandbox"), "allow-scripts allow-pointer-lock");
        assert!(!value(&game, "allow").contains("picture-in-picture"));
        assert_eq!(game.last().unwrap().0, "src");
    }

    #[test]
    fn a_film_leaves_the_page_only_where_there_are_windows_for_it() {
        let player = |kind| {
            PageSource::Player(PlayerPage {
                server: "https://chat.example.com".to_owned(),
                address: "https://open.spotify.com/embed/track/1".to_owned(),
                title: "A song".to_owned(),
                kind,
                locale: "en".to_owned(),
            })
        };
        let song = of(&player(PlayerKind::Rich), true);
        assert!(value(&song, "allow").ends_with("picture-in-picture"));
        assert_eq!(value(&song, "referrerpolicy"), "no-referrer");
        assert_eq!(value(&song, "title"), "A song");

        let film = of(&player(PlayerKind::Video), false);
        assert!(!value(&film, "allow").contains("picture-in-picture"));
        assert_eq!(value(&film, "sandbox"), "");
    }
}
