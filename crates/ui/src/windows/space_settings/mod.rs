//! The settings of a space.

mod bans;
mod change;
mod games;
mod members;
mod overview;
mod roles;
mod soundboard;
mod stickers;

use dioxus::prelude::*;
use veyvox_domain::{ids::SpaceId, permissions::Permissions};

use super::{SettingsFrame, Tab, Tabs, use_windows};
use crate::{
    account::use_view,
    parts::{Avatar, Family},
    pocket::shapes,
    texts::{Texts, use_texts},
};

/// The pages, in their order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum SpaceTab {
    #[default]
    Overview,
    Soundboard,
    Stickers,
    Members,
    Roles,
    Bans,
    Games,
}

impl SpaceTab {
    const GENERAL: [Self; 3] = [Self::Overview, Self::Soundboard, Self::Stickers];
    const MANAGEMENT: [Self; 4] = [Self::Members, Self::Roles, Self::Bans, Self::Games];

    const fn name(self) -> &'static str {
        match self {
            Self::Overview => "spaces:settings.nav.tabs.overview",
            Self::Soundboard => "spaces:soundboardTab",
            Self::Stickers => "spaces:stickers.title",
            Self::Members => "common:labels.members",
            Self::Roles => "spaces:settings.nav.tabs.roles",
            Self::Bans => "spaces:settings.nav.tabs.bans",
            Self::Games => "spaces:settings.nav.tabs.games",
        }
    }

    const fn shape(self) -> &'static str {
        const BANS: &str = "M18.364 18.364A9 9 0 005.636 5.636m12.728 12.728A9 9 0 015.636 5.636m12.728 12.728L5.636 5.636";
        match self {
            Self::Overview => shapes::GENERAL,
            Self::Soundboard => shapes::SPEAKER,
            Self::Stickers => shapes::STICKERS,
            Self::Members => shapes::PEOPLE,
            Self::Roles => shapes::PRIVACY,
            Self::Bans => BANS,
            Self::Games => shapes::GAMES,
        }
    }

    /// Whether somebody who can do this may open it.
    fn is_there(self, can: Permissions) -> bool {
        match self {
            Self::Overview | Self::Members => true,
            Self::Soundboard | Self::Games => can.contains(Permissions::MANAGE_SPACE),
            Self::Stickers => {
                can.intersects(Permissions::CREATE_STICKERS | Permissions::MANAGE_STICKERS)
            }
            Self::Roles => can.contains(Permissions::MANAGE_ROLES),
            Self::Bans => can.contains(Permissions::BAN_MEMBERS),
        }
    }
}

fn groups(can: Permissions, texts: Texts) -> Vec<Tabs<SpaceTab>> {
    let group = |title: &str, tabs: &[SpaceTab]| Tabs {
        title: texts.get(title),
        tabs: tabs
            .iter()
            .filter(|tab| tab.is_there(can))
            .map(|tab| Tab {
                shape: Some(tab.shape()),
                ..Tab::new(*tab, texts.get(tab.name()))
            })
            .collect(),
    };
    vec![
        group("spaces:settings.nav.general", &SpaceTab::GENERAL),
        group("spaces:settings.nav.management", &SpaceTab::MANAGEMENT),
    ]
}

#[component]
pub(super) fn SpaceSettings(space: SpaceId, first: SpaceTab) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let mut open = use_signal(|| first);
    let known = use_view(move |world| {
        let space = world.space(space)?;
        let about = &space.space;
        let picture = (about.icon.clone(), about.avatar_color.clone());
        Some((about.name.clone(), picture, space.my_permissions))
    });
    let known = known.flatten();
    let can = known.as_ref().map(|(_, _, can)| *can);
    use_effect(use_reactive!(|can| match can {
        // It is gone, or somebody else decides now.
        None => windows.close(),
        Some(can) if !open.peek().is_there(can) => open.set(SpaceTab::Overview),
        Some(_) => {}
    }));
    let Some((name, (picture, color), can)) = known else {
        return rsx! {};
    };
    let card = rsx! {
        Avatar {
            picture,
            name: name.clone(),
            id: space.to_string(),
            color,
            size: 36,
            family: Family::Space,
        }
        div { class: "min-w-0",
            div { class: "text-sm font-medium text-txt-primary truncate", {name} }
        }
    };
    let tab = Some(open()).filter(|tab| tab.is_there(can));
    rsx! {
        SettingsFrame {
            card,
            groups: groups(can, texts),
            open,
            onclose: move |()| windows.close(),
            div { class: "settings-page",
                match tab.unwrap_or_default() {
                    SpaceTab::Overview => rsx! {
                        overview::Overview { space }
                    },
                    SpaceTab::Soundboard => rsx! {
                        soundboard::Soundboard { space }
                    },
                    SpaceTab::Stickers => rsx! {
                        stickers::Stickers { space }
                    },
                    SpaceTab::Members => rsx! {
                        members::Members { space }
                    },
                    SpaceTab::Roles => rsx! {
                        roles::Roles { space }
                    },
                    SpaceTab::Bans => rsx! {
                        bans::Bans { space }
                    },
                    SpaceTab::Games => rsx! {
                        games::Games { space }
                    },
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::nobody_special(Permissions::empty(), &[SpaceTab::Overview, SpaceTab::Members])]
    #[case::artist(
        Permissions::CREATE_STICKERS,
        &[SpaceTab::Overview, SpaceTab::Stickers, SpaceTab::Members]
    )]
    #[case::moderator(
        Permissions::BAN_MEMBERS,
        &[SpaceTab::Overview, SpaceTab::Members, SpaceTab::Bans]
    )]
    fn pages_are_there_for_who_can_use_them(
        #[case] can: Permissions,
        #[case] expected: &[SpaceTab],
    ) {
        let all = [SpaceTab::GENERAL.as_slice(), &SpaceTab::MANAGEMENT].concat();
        let there: Vec<_> = all.into_iter().filter(|tab| tab.is_there(can)).collect();
        assert_eq!(there, expected);
    }
}
