//! Our page around the page of others. It is never asked for from a network: whoever shows it
//! answers the request itself.

use serde_json::json;

use crate::{
    engine::PageSource,
    fence::Fence,
    frame::{SCRIPT, attributes},
};

const STYLE: &str = include_str!("page/page.css");
const SHOW: &str = include_str!("page/show.js");

/// The page, as it is answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Own {
    /// The page.
    pub body: String,
    /// Its content security policy.
    pub policy: String,
}

impl Own {
    /// The one around this. `nonce` is a word that nobody else can know, and `engine` is what
    /// JavaScript calls the way to the app, or the promise of one, see `bridge.js`.
    #[must_use]
    pub fn around(source: &PageSource, fence: &Fence, nonce: &str, engine: &str) -> Self {
        let locale = match source {
            PageSource::Game(game) => &game.locale,
            PageSource::Player(player) => &player.locale,
        };
        let assets = fence.assets();
        // A window of its own would be one that nobody draws.
        let guest = json!({
            "assets": assets,
            "attributes": attributes(source, fence, false),
        });
        // Nothing in it can end the script.
        let guest = guest.to_string().replace('<', "\\u003c");
        let language = locale
            .chars()
            .filter(|it| it.is_ascii_alphanumeric() || *it == '-')
            .collect::<String>();
        let body = format!(
            "<!doctype html><html lang=\"{language}\"><meta charset=\"utf-8\">\
             <style nonce=\"{nonce}\">{STYLE}</style><body><script nonce=\"{nonce}\">\
             (async () => {{ 'use strict'; const engine = await ({engine});\n{SCRIPT}\n{SHOW}\n\
             show(engine, {guest}); }})();</script></body></html>"
        );
        let assets = assets.unwrap_or_else(|| "'none'".to_owned());
        let policy = format!(
            "default-src 'none'; script-src 'nonce-{nonce}'; style-src 'nonce-{nonce}'; \
             frame-src {}; connect-src {assets}; media-src {assets}; base-uri 'none'; \
             form-action 'none'",
            fence.frames(),
        );
        Self { body, policy }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{PlayerKind, PlayerPage};

    fn player(title: &str, kind: PlayerKind) -> Own {
        let source = PageSource::Player(PlayerPage {
            server: "https://chat.example.com".to_owned(),
            address: "https://player.vimeo.com/video/1".to_owned(),
            title: title.to_owned(),
            kind,
            locale: "pt-BR\"><script>".to_owned(),
        });
        let fence = Fence::around(&source).unwrap();
        let nonce = title.len().to_string();
        Own::around(&source, &fence, &nonce, "globalThis.veyvox")
    }

    #[test]
    fn nothing_of_others_can_become_a_script() {
        let own = player("</script><script>alert(1)</script>", PlayerKind::Video);
        assert_eq!(own.body.matches("<script").count(), 1);
        assert_eq!(own.body.matches("</script>").count(), 1);
        assert!(own.body.contains("lang=\"pt-BRscript\""));
    }

    #[test]
    fn only_the_page_of_the_others_can_be_in_the_frame() {
        let own = player("", PlayerKind::Rich);
        assert!(own.policy.contains("frame-src https://player.vimeo.com;"));
        assert!(own.policy.contains("connect-src 'none'"));
        assert!(!own.policy.contains("unsafe"));
        assert!(
            own.body
                .contains("allow-scripts allow-same-origin allow-popups")
        );
    }
}
