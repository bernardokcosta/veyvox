//! The tiles of a call on a phone. What is done with the call is around them, on its screen.

use dioxus::prelude::*;
use veyvox_domain::ids::UserId;

use super::{
    super::{tiles::TileKey, use_look, use_phone},
    bar::FILL_NO_MORE,
    chrome::use_chrome,
    grid::{Grid, use_people},
};
use crate::{parts::Icon, texts::use_texts};

/// The share that is shown by itself, until the person chooses something else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Leading {
    shown: Option<TileKey>,
    /// The person chose. Nothing is shown by itself any more.
    is_over: bool,
}

impl Leading {
    /// What is large next, seen from what is large now and the first share that is watched.
    /// `None` leaves it as it is.
    fn follow(&mut self, focus: Option<TileKey>, share: Option<TileKey>) -> Option<TileKey> {
        if focus != self.shown {
            self.is_over = true;
        }
        if self.is_over || share.is_none() || share == focus {
            return None;
        }
        self.shown = share;
        share
    }
}

/// Whose share is shown by itself: not the own one, which would show this screen inside of
/// itself without end.
fn use_first_share() -> Memo<Option<UserId>> {
    let phone = use_phone();
    let people = use_people();
    use_memo(move || {
        let session = phone.session();
        let session = session.read();
        let people = people.read();
        let mut others = people.iter().filter(|it| !it.is_own && it.shares_screen);
        others.find(|it| session.watches(it.id)).map(|it| it.id)
    })
}

/// Everybody in the call and what they show.
#[component]
pub(crate) fn PocketStage() -> Element {
    let texts = use_texts();
    let look = use_look();
    let (mut focus, mut is_full) = (look.focus, look.is_full);
    let chrome = use_chrome(is_full.into());
    let share = use_first_share();
    let mut leading = use_hook(|| CopyValue::new(Leading::default()));
    use_effect(move || {
        let share = share().map(|user| TileKey {
            user,
            is_screen: true,
        });
        let next = leading.write().follow(focus(), share);
        if next.is_some() {
            focus.set(next);
        }
    });
    // Whoever comes back begins with everybody.
    use_drop(move || {
        focus.set(None);
        is_full.set(false);
    });
    rsx! {
        div {
            class: "relative flex-1 min-h-0 flex flex-col overflow-hidden",
            ontouchstart: move |_| {
                if is_full() {
                    chrome.show();
                }
            },
            onmousemove: move |_| {
                if is_full() {
                    chrome.show();
                }
            },
            Grid {}
            if is_full() {
                button {
                    r#type: "button",
                    class: "absolute top-2 right-2 z-30 w-11 h-11 rounded-full bg-black/60 text-white flex items-center justify-center transition-opacity duration-300 {chrome.class()}",
                    "aria-label": texts.get("voice:controls.exitFullscreen"),
                    onclick: move |_| is_full.set(false),
                    Icon { shape: FILL_NO_MORE, size: 22 }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHARE: Option<TileKey> = Some(TileKey {
        user: UserId::new(2),
        is_screen: true,
    });
    const OTHER: Option<TileKey> = Some(TileKey {
        user: UserId::new(3),
        is_screen: true,
    });

    #[test]
    fn the_first_share_is_shown_by_itself() {
        let mut leading = Leading::default();

        assert_eq!(leading.follow(None, None), None);
        assert_eq!(leading.follow(None, SHARE), SHARE);
        assert_eq!(leading.follow(SHARE, SHARE), None);
    }

    #[test]
    fn another_share_follows_the_one_that_ended() {
        let mut leading = Leading::default();
        leading.follow(None, SHARE);

        assert_eq!(leading.follow(SHARE, OTHER), OTHER);
    }

    #[test]
    fn nothing_is_shown_by_itself_once_somebody_chose() {
        let mut leading = Leading::default();
        leading.follow(None, SHARE);

        assert_eq!(leading.follow(None, SHARE), None);
        assert_eq!(leading.follow(None, OTHER), None);
    }
}
