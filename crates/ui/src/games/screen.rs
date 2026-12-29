//! What a game may do with the screen: on a phone have all of it, held the way it wants, and
//! anywhere keep it from going dark.

use dioxus::prelude::*;
use veyvox_pages::engine::{Fact, Orientation, Presentation};

use super::arcade::Arcade;
use crate::{layout::use_layout, pages::Library};

/// What the game asked for, and what somebody made of it.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Presenting {
    requested: Signal<Option<Presentation>>,
    /// Somebody wants the call back. It lasts until they open the game again.
    is_suspended: Signal<bool>,
    /// What is in effect.
    applied: Signal<Presentation>,
}

impl Presenting {
    pub(super) fn new(library: &Library) -> Self {
        Self {
            requested: Signal::new(None),
            is_suspended: Signal::new(false),
            applied: library.presented(),
        }
    }

    /// The game wants this, or a new one begins and wants nothing yet.
    pub(super) fn request(mut self, wanted: Option<Presentation>) {
        self.requested.set(wanted);
        if wanted.is_none() {
            self.suspend(false);
        }
    }

    pub(super) fn suspend(mut self, is_suspended: bool) {
        if *self.is_suspended.peek() != is_suspended {
            self.is_suspended.set(is_suspended);
        }
    }

    pub(super) fn applied(self) -> Presentation {
        (self.applied)()
    }

    /// Whether the game would have the whole screen if nobody had taken it back.
    pub(super) fn can_return(self) -> bool {
        (self.is_suspended)() && (self.requested)().is_some_and(|it| it.is_immersive)
    }
}

/// What a game gets of what it asked for.
fn granted(requested: Option<Presentation>, is_on_screen: bool, may_fill: bool) -> Presentation {
    let requested = requested.filter(|_| is_on_screen).unwrap_or_default();
    let is_immersive = may_fill && requested.is_immersive;
    Presentation {
        is_immersive,
        orientation: if is_immersive {
            requested.orientation
        } else {
            Orientation::Any
        },
        keep_awake: requested.keep_awake,
    }
}

impl Arcade {
    /// Gives the game that is seen what it asked for, as far as that is possible.
    pub(super) fn use_screen(self) {
        let own = self.presenting;
        let layout = use_layout();
        let is_on_screen = use_memo(move || self.is_on_screen());
        use_effect(move || {
            if !is_on_screen() {
                own.suspend(false);
            }
        });
        let wanted = use_memo(move || {
            let may_fill = layout.is_pocket() && !(own.is_suspended)();
            granted((own.requested)(), is_on_screen(), may_fill)
        });
        use_effect(move || self.library.peek().present(wanted()));
        let mut had_all = use_hook(|| CopyValue::new(false));
        use_effect(move || {
            let applied = own.applied();
            self.page.tell(Fact::Presentation(applied));
            let has_lost = *had_all.peek() && !applied.is_immersive;
            had_all.set(applied.is_immersive);
            // They left it with a key or a gesture, so they want what it covers.
            if has_lost && wanted.peek().is_immersive {
                own.suspend(true);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const EVERYTHING: Presentation = Presentation {
        is_immersive: true,
        orientation: Orientation::Landscape,
        keep_awake: true,
    };
    const AWAKE: Presentation = Presentation {
        is_immersive: false,
        orientation: Orientation::Any,
        keep_awake: true,
    };

    #[rstest]
    #[case::on_a_phone(Some(EVERYTHING), true, true, EVERYTHING)]
    #[case::on_a_computer(Some(EVERYTHING), true, false, AWAKE)]
    #[case::elsewhere(Some(EVERYTHING), false, true, Presentation::default())]
    #[case::it_only_stays_on(Some(AWAKE), true, true, AWAKE)]
    #[case::it_asked_for_nothing(None, true, true, Presentation::default())]
    fn a_game_gets_the_screen_only_while_it_is_seen(
        #[case] requested: Option<Presentation>,
        #[case] is_on_screen: bool,
        #[case] may_fill: bool,
        #[case] expected: Presentation,
    ) {
        assert_eq!(granted(requested, is_on_screen, may_fill), expected);
    }
}
