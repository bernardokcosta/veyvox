//! What is wrong with a shared screen, once it is wrong for more than a moment.

use std::time::Duration;

use dioxus::prelude::*;
use veyvox_call::{
    engine::HeldBack,
    inspection::{Band, Inspection},
    session::{Connection, Quality, Session},
};
use veyvox_client::time::sleep;
use veyvox_domain::ids::UserId;

use super::super::{use_call, use_inspection};

/// One look is nothing: a new size of the pictures looks like this too.
const LOOKS: u32 = 3;
/// How long it has to be well before nothing is said any more.
const WELL: Duration = Duration::from_secs(5);
/// Freezes between two looks.
const MANY_FREEZES: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Trouble {
    SharerNetwork,
    SharerComputer,
    OwnNetwork,
    Reconnecting,
}

impl Trouble {
    pub(super) const fn text(self) -> &'static str {
        match self {
            Self::SharerNetwork => "voice:streamDiagnostics.publisherNetwork",
            Self::SharerComputer => "voice:streamDiagnostics.publisherCpu",
            Self::OwnNetwork => "voice:streamDiagnostics.viewerNetwork",
            Self::Reconnecting => "voice:streamDiagnostics.reconnecting",
        }
    }

    /// What the last look says. `user` is `None` for the own share.
    fn of(
        connection: Connection,
        quality: Quality,
        seen: Option<&Inspection>,
        user: Option<UserId>,
    ) -> Option<Self> {
        if connection == Connection::Reconnecting {
            return Some(Self::Reconnecting);
        }
        let flow = seen.and_then(|seen| seen.screen_of(user));
        let film = flow.and_then(|flow| flow.pictures.as_ref());
        let is_poor = matches!(quality, Quality::Poor | Quality::Lost);
        if user.is_none() {
            return match film.and_then(|film| film.held_back) {
                Some(HeldBack::Cpu) => Some(Self::SharerComputer),
                Some(HeldBack::Bandwidth) => Some(Self::SharerNetwork),
                _ => is_poor.then_some(Self::SharerNetwork),
            };
        }
        let is_bad = is_poor
            || flow.is_some_and(|flow| {
                flow.lost_percent
                    .is_some_and(|lost| Band::of_loss(lost) == Band::Bad)
                    || flow
                        .jitter_ms
                        .is_some_and(|jitter| Band::of_jitter(jitter) == Band::Bad)
            })
            || film.is_some_and(|film| film.freezes.unwrap_or(0) >= MANY_FREEZES);
        is_bad.then_some(Self::OwnNetwork)
    }
}

/// What is wrong with the share of somebody, or with the own one.
pub(super) fn use_trouble(user: Option<UserId>) -> Option<Trouble> {
    let inspection = use_inspection();
    let now = use_call(|session: &Session| (session.connection(), session.quality()));
    let now = use_memo(use_reactive!(|now| now));
    let mut looks = use_signal(|| 0_u32);
    let mut shown = use_signal(|| None::<Trouble>);
    use_effect(move || {
        let (connection, quality) = now();
        let found = Trouble::of(connection, quality, inspection.read().as_ref(), user);
        let before = *looks.peek();
        match found {
            Some(found) => {
                looks.set(before + 1);
                let is_sure = found == Trouble::Reconnecting || before + 1 >= LOOKS;
                if is_sure && *shown.peek() != Some(found) {
                    shown.set(Some(found));
                }
            }
            None if before > 0 => {
                looks.set(0);
                spawn(async move {
                    sleep(WELL).await;
                    if *looks.peek() == 0 && shown.peek().is_some() {
                        shown.set(None);
                    }
                });
            }
            None => {}
        }
    });
    shown()
}

/// Something that is received, or sent, is looked at. In a component of its own, so that
/// nothing is measured for a share that nobody watches.
#[component]
pub(super) fn TroubleLine(user: Option<UserId>, class: String) -> Element {
    let texts = crate::texts::use_texts();
    let trouble = use_trouble(user);
    rsx! {
        if let Some(trouble) = trouble {
            div { class: "{class} min-w-0 max-w-full px-2 bg-black/75 border border-status-idle/40 flex items-center text-[10px] leading-[15px] text-white/90 truncate",
                {texts.get(trouble.text())}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case(Connection::Reconnecting, Quality::Good, Some(Trouble::Reconnecting))]
    #[case(Connection::Connected, Quality::Good, None)]
    #[case(Connection::Connected, Quality::Poor, Some(Trouble::OwnNetwork))]
    fn the_connection_says_what_is_wrong_before_any_numbers(
        #[case] connection: Connection,
        #[case] quality: Quality,
        #[case] expected: Option<Trouble>,
    ) {
        let found = Trouble::of(connection, quality, None, Some(UserId::new(2)));

        assert_eq!(found, expected);
    }

    #[test]
    fn a_poor_connection_of_the_sharer_is_theirs() {
        let found = Trouble::of(Connection::Connected, Quality::Poor, None, None);

        assert_eq!(found, Some(Trouble::SharerNetwork));
    }
}
