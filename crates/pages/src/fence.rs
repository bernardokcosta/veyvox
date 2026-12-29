//! What a page of others may reach.
//!
//! The engine opens a page of our own, which has the page of the others in a frame, as a
//! browser does. Ours is never asked for from a network, but it stands at an address of the
//! server: games may only be framed there, and other sites learn where they are shown.

use url::Url;

use crate::engine::{PageSource, PlayerKind};

/// Where our own page is, on every server. The engine answers it itself.
const OWN_PATH: &str = "/.veyvox/page";

/// The players that may be shown, the same as in `crates/server/src/http/headers.rs`.
const PLAYERS: [&str; 3] = [
    "https://www.youtube-nocookie.com",
    "https://player.vimeo.com",
    "https://open.spotify.com",
];

/// Where a frame is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Depth {
    /// The page itself, which is ours.
    Own,
    /// The frame in it: the game, or the player.
    Guest,
    /// A frame that the guest made.
    Deeper,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Guest {
    /// Everything of a version of a game is below this path.
    Game(String),
    /// The origin of a player.
    Player(url::Origin),
}

/// What one page may reach.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fence {
    own: Url,
    guest: Url,
    kind: Guest,
}

impl Fence {
    /// The one around this page, or nothing if it names something that is never shown.
    #[must_use]
    pub fn around(source: &PageSource) -> Option<Self> {
        match source {
            PageSource::Game(game) => {
                let own = own(&game.server)?;
                let mut assets = own.clone();
                assets.path_segments_mut().ok()?.clear().extend([
                    "api",
                    "games",
                    &game.game_id,
                    "v",
                    &game.version,
                    "assets",
                    "",
                ]);
                let mut guest = assets.join("index.html").ok()?;
                guest.query_pairs_mut().append_pair("r", &game.room_id);
                Some(Self {
                    own,
                    guest,
                    kind: Guest::Game(assets.path().to_owned()),
                })
            }
            PageSource::Player(player) => {
                let own = own(&player.server)?;
                let mut guest = Url::parse(&player.address).ok()?;
                let origin = guest.origin();
                if !PLAYERS.contains(&origin.ascii_serialization().as_str()) {
                    return None;
                }
                if player.kind == PlayerKind::Video {
                    guest
                        .query_pairs_mut()
                        .append_pair("autoplay", "1")
                        .append_pair("origin", &own.origin().ascii_serialization());
                }
                Some(Self {
                    own,
                    guest,
                    kind: Guest::Player(origin),
                })
            }
        }
    }

    /// Where our own page is.
    #[must_use]
    pub fn own(&self) -> &str {
        self.own.as_str()
    }

    /// What our page shows in its frame.
    #[must_use]
    pub fn guest(&self) -> &str {
        self.guest.as_str()
    }

    /// What our page may have in its frame, for its content security policy.
    #[must_use]
    pub fn frames(&self) -> String {
        match &self.kind {
            Guest::Game(path) => format!("{}{path}", self.own.origin().ascii_serialization()),
            Guest::Player(origin) => origin.ascii_serialization(),
        }
    }

    /// Below what everything of a game is. Players have nothing like that.
    #[must_use]
    pub fn assets(&self) -> Option<String> {
        matches!(self.kind, Guest::Game(_)).then(|| self.frames())
    }

    /// Whether an address is our own page.
    #[must_use]
    pub fn is_own(&self, address: &str) -> bool {
        address == self.own.as_str()
    }

    /// Whether a frame may go there.
    #[must_use]
    pub fn may_go(&self, depth: Depth, address: &str) -> bool {
        match (depth, &self.kind) {
            (Depth::Own, _) => self.is_own(address),
            (Depth::Guest, Guest::Game(_)) => self.is_asset(address),
            (Depth::Guest, Guest::Player(origin)) => {
                Url::parse(address).is_ok_and(|address| address.origin() == *origin)
            }
            // The rules of its server allow a game none.
            (Depth::Deeper, Guest::Game(_)) => false,
            (Depth::Deeper, Guest::Player(_)) => {
                is_web(address) || address.starts_with("about:") || is_local(address)
            }
        }
    }

    /// Whether something may be loaded from there.
    #[must_use]
    pub fn may_load(&self, address: &str) -> bool {
        match &self.kind {
            Guest::Game(_) => self.is_own(address) || self.is_asset(address) || is_local(address),
            Guest::Player(_) => is_web(address) || is_local(address),
        }
    }

    /// What the browser of the system opens when a page wants a window of its own. Games
    /// may not have one.
    #[must_use]
    pub fn leads_out(&self, address: &str) -> Option<String> {
        let is_player = matches!(self.kind, Guest::Player(_));
        (is_player && is_web(address)).then(|| address.to_owned())
    }

    fn is_asset(&self, address: &str) -> bool {
        let Guest::Game(path) = &self.kind else {
            return false;
        };
        Url::parse(address).is_ok_and(|address| {
            address.origin() == self.own.origin() && address.path().starts_with(path)
        })
    }
}

fn own(server: &str) -> Option<Url> {
    let server = Url::parse(server).ok()?;
    if !matches!(server.scheme(), "http" | "https") || !server.has_host() {
        return None;
    }
    server.join(OWN_PATH).ok()
}

fn is_web(address: &str) -> bool {
    Url::parse(address).is_ok_and(|address| matches!(address.scheme(), "http" | "https"))
}

/// Whether it is something that a page made itself.
fn is_local(address: &str) -> bool {
    address.starts_with("data:") || address.starts_with("blob:")
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::{bridge::tests::page, engine::PlayerPage};

    fn game() -> Fence {
        Fence::around(&PageSource::Game(Box::new(page()))).unwrap()
    }

    fn player(address: &str, kind: PlayerKind) -> Option<Fence> {
        Fence::around(&PageSource::Player(PlayerPage {
            server: "https://chat.example.com".to_owned(),
            address: address.to_owned(),
            title: String::new(),
            kind,
            locale: "en".to_owned(),
        }))
    }

    #[test]
    fn a_game_is_shown_from_its_own_folder() {
        let fence = game();
        assert_eq!(fence.own(), "https://chat.example.com/.veyvox/page");
        assert_eq!(
            fence.guest(),
            "https://chat.example.com/api/games/juno/v/1.0.0/assets/index.html?r=r1"
        );
    }

    #[rstest]
    #[case("https://chat.example.com/api/games/juno/v/1.0.0/assets/a.js", true)]
    #[case(
        "https://chat.example.com/api/games/juno/v/1.0.0/assets/../../../../../users/me",
        false
    )]
    #[case(
        "https://chat.example.com/api/games/juno/v/1.0.0/assets/%2e%2e/a.js",
        false
    )]
    #[case("https://chat.example.com/api/games/jolf/v/1.0.0/assets/a.js", false)]
    #[case("https://chat.example.com/", false)]
    #[case("http://chat.example.com/api/games/juno/v/1.0.0/assets/a.js", false)]
    #[case("https://example.org/api/games/juno/v/1.0.0/assets/a.js", false)]
    #[case("file:///etc/passwd", false)]
    fn a_game_reaches_only_its_own_files(#[case] address: &str, #[case] is_allowed: bool) {
        assert_eq!(game().may_go(Depth::Guest, address), is_allowed);
        assert_eq!(game().may_load(address), is_allowed);
        assert!(!game().may_go(Depth::Own, address));
        assert!(!game().may_go(Depth::Deeper, address));
        assert_eq!(game().leads_out(address), None);
    }

    #[test]
    fn a_name_cannot_lead_out_of_the_folder_of_games() {
        let mut page = page();
        page.game_id = "../../users".to_owned();
        let fence = Fence::around(&PageSource::Game(Box::new(page))).unwrap();
        assert!(fence.guest().contains("/api/games/..%2F..%2Fusers/v/"));
    }

    #[test]
    fn a_video_starts_by_itself_and_learns_where_it_is_shown() {
        let address = "https://www.youtube-nocookie.com/embed/abc";
        let fence = player(address, PlayerKind::Video).unwrap();
        assert_eq!(
            fence.guest(),
            format!("{address}?autoplay=1&origin=https%3A%2F%2Fchat.example.com")
        );
        let address = "https://open.spotify.com/embed/track/abc";
        let fence = player(address, PlayerKind::Rich).unwrap();
        assert_eq!(fence.guest(), address);
    }

    #[rstest]
    #[case("https://www.youtube.com/embed/abc")]
    #[case("http://player.vimeo.com/video/1")]
    #[case("https://player.vimeo.com.example.org/video/1")]
    #[case("javascript:alert(1)")]
    fn other_players_are_not_shown(#[case] address: &str) {
        assert_eq!(player(address, PlayerKind::Video), None);
    }

    #[test]
    fn a_player_stays_on_its_site_and_its_links_lead_out() {
        let fence = player("https://player.vimeo.com/video/1", PlayerKind::Video).unwrap();
        assert!(fence.may_go(Depth::Guest, "https://player.vimeo.com/video/2"));
        assert!(!fence.may_go(Depth::Guest, "https://vimeo.com/1"));
        assert!(!fence.may_go(Depth::Own, "https://player.vimeo.com/video/2"));
        assert!(!fence.may_go(Depth::Deeper, "file:///etc/passwd"));
        assert!(!fence.may_load("file:///etc/passwd"));
        assert_eq!(
            fence.leads_out("https://vimeo.com/1").as_deref(),
            Some("https://vimeo.com/1")
        );
        assert_eq!(fence.leads_out("javascript:alert(1)"), None);
    }

    #[test]
    fn a_server_has_to_be_one() {
        for server in ["file:///x", "chat.example.com", ""] {
            assert_eq!(own(server), None, "{server}");
        }
    }
}
