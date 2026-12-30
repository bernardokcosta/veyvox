//! The settings of the account and of this device, and for admins those of the server.

mod account;
mod android;
mod appearance;
mod bots;
mod desktop;
mod developer;
mod downloads;
mod games;
pub(crate) mod instance;
mod keybinds;
mod notifications;
mod page;
mod privacy;
mod stickers;
mod terms;
mod voice;

use dioxus::prelude::*;
use veyvox_domain::ids::UserId;
use veyvox_protocol::InstanceInfo;

use super::{SettingsFrame, Tab, Tabs, use_windows};
use crate::{
    account::{use_api, use_view},
    desk::use_desk,
    host::use_host,
    parts::{Avatar, Drawn, SourceLink},
    pocket::shapes,
    texts::{Texts, use_texts},
    updates::use_updates,
};

/// The pages, in their order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum SettingsTab {
    #[default]
    Account,
    Appearance,
    Voice,
    Notifications,
    Privacy,
    Stickers,
    Keybinds,
    Desktop,
    /// Only on such a phone, instead of the one before.
    Android,
    Developer,
    Terms,
    /// Only for who writes programs.
    Bots,
    /// Only for admins.
    Instance,
}

impl SettingsTab {
    /// All of them, under the names of what they are about: the account, which is the same
    /// everywhere, this device, the rest, and the server.
    const GROUPS: [(&'static str, &'static [Self]); 4] = [
        (
            "settings:nav.userSettings",
            &[Self::Account, Self::Privacy, Self::Stickers],
        ),
        (
            "settings:nav.appSettings",
            &[
                Self::Appearance,
                Self::Voice,
                Self::Notifications,
                Self::Keybinds,
                Self::Desktop,
                Self::Android,
            ],
        ),
        (
            "settings:nav.more",
            &[Self::Developer, Self::Bots, Self::Terms],
        ),
        ("settings:nav.administration", &[Self::Instance]),
    ];

    /// Those that are there, without groups of which nothing is left.
    pub(crate) fn groups(standing: Standing) -> Vec<(&'static str, Vec<Self>)> {
        let groups = Self::GROUPS.into_iter().map(|(title, tabs)| {
            let tabs = tabs.iter().copied().filter(|tab| tab.is_there(standing));
            (title, tabs.collect::<Vec<_>>())
        });
        groups.filter(|(_, tabs)| !tabs.is_empty()).collect()
    }

    pub(crate) const fn shape(self) -> &'static str {
        match self {
            Self::Account => shapes::ACCOUNT,
            Self::Appearance => shapes::APPEARANCE,
            Self::Voice => shapes::VOICE,
            Self::Notifications => shapes::NOTIFICATIONS,
            Self::Privacy => shapes::PRIVACY,
            Self::Stickers => shapes::STICKERS,
            Self::Keybinds => shapes::KEYBINDS,
            Self::Desktop => shapes::DESKTOP,
            Self::Android => shapes::ANDROID,
            Self::Developer => shapes::DEVELOPER,
            Self::Bots => shapes::BOTS,
            Self::Terms => shapes::TERMS,
            Self::Instance => shapes::INSTANCE,
        }
    }

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Account => "settings:nav.tabs.account",
            Self::Appearance => "settings:nav.tabs.appearance",
            Self::Voice => "settings:nav.tabs.voice",
            Self::Notifications => "settings:nav.tabs.notifications",
            Self::Privacy => "settings:nav.tabs.privacy",
            Self::Stickers => "settings:nav.tabs.stickers",
            Self::Keybinds => "settings:nav.tabs.keybinds",
            Self::Desktop => "settings:nav.tabs.desktop",
            Self::Android => "settings:nav.tabs.android",
            Self::Developer => "settings:nav.tabs.developer",
            Self::Bots => "settings:nav.tabs.bots",
            Self::Terms => "settings:nav.tabs.terms",
            Self::Instance => "settings:nav.tabs.instance",
        }
    }

    pub(crate) const fn is_there(self, standing: Standing) -> bool {
        match self {
            Self::Bots => standing.writes_programs,
            Self::Instance => standing.is_admin,
            Self::Android => standing.is_android,
            // Both are on the page of the phone there.
            Self::Desktop | Self::Notifications => !standing.is_android,
            _ => true,
        }
    }
}

/// Who somebody is and what they use, as far as it decides which pages there are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Standing {
    pub(crate) is_admin: bool,
    pub(crate) writes_programs: bool,
    /// Whether this is the app on such a phone.
    pub(crate) is_android: bool,
}

/// `None` while nothing is known.
pub(crate) fn use_standing() -> Option<Standing> {
    let host = use_host();
    let is_android = use_hook(|| host.permits().is_some());
    use_view(move |world| {
        let me = world.me();
        Standing {
            is_admin: me.is_admin,
            writes_programs: me.own.is_some_and(|own| own.developer_mode),
            is_android,
        }
    })
}

/// The pages for this person, under their names.
fn groups(standing: Standing, texts: Texts, instance: &Tab<SettingsTab>) -> Vec<Tabs<SettingsTab>> {
    let tab = |tab: SettingsTab| Tab {
        shape: Some(tab.shape()),
        ..if tab == instance.id {
            instance.clone()
        } else {
            Tab::new(tab, texts.get(tab.name()))
        }
    };
    let groups = SettingsTab::groups(standing).into_iter();
    groups
        .map(|(title, tabs)| Tabs {
            title: texts.get(title),
            tabs: tabs.into_iter().map(tab).collect(),
        })
        .collect()
}

/// Who is signed in, as the top of the window shows them.
#[derive(Debug, Clone, PartialEq)]
struct Me {
    id: UserId,
    name: String,
    username: String,
    picture: Option<String>,
    color: Option<String>,
}

#[component]
pub(super) fn Settings(first: SettingsTab) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let desk = use_desk();
    let api = use_api();
    let me = use_view(|world| {
        let me = world.me();
        Me {
            id: me.id,
            name: me.shown_name().to_owned(),
            username: me.username.clone(),
            picture: me.avatar.clone(),
            color: me.avatar_color.clone(),
        }
    });
    let mut open = use_signal(|| first);
    use_effect(use_reactive!(|first| open.set(first)));
    let mut info = use_signal(|| None::<InstanceInfo>);
    use_future(move || async move {
        let Some(api) = api.peek().clone() else {
            return;
        };
        // Without an answer the link to the source is not there.
        if let Ok(answer) = api.instance_info().await {
            info.set(Some(answer));
        }
    });

    let mut section = use_signal(instance::Section::default);
    let onsection = use_callback(move |next| section.set(next));
    let updates = use_updates();
    let instance = Tab {
        has_news: updates.has_news(),
        below: Some(rsx! {
            instance::Sections { open: section(), onopen: onsection }
        }),
        ..Tab::new(
            SettingsTab::Instance,
            texts.get(SettingsTab::Instance.name()),
        )
    };
    let standing = use_standing();
    use_effect(use_reactive!(|standing| {
        if standing.is_some_and(|standing| !open().is_there(standing)) {
            open.set(SettingsTab::Developer);
        }
    }));
    let Some(me) = me else {
        return rsx! {};
    };
    let card = rsx! {
        Avatar {
            picture: me.picture,
            name: me.name.clone(),
            id: me.id.to_string(),
            color: me.color,
            size: 40,
        }
        div { class: "min-w-0",
            div { class: "text-sm font-semibold text-txt-primary truncate", {me.name} }
            div { class: "text-xs text-txt-tertiary truncate", dir: "ltr", "@{me.username}" }
        }
    };
    let foot = rsx! {
        div { class: "flex-shrink-0",
            button {
                r#type: "button",
                class: "w-full flex items-center gap-2.5 text-left px-[18px] py-2 rounded-lg text-sm text-txt-danger hover:bg-accent-rose/10 transition-colors touch:min-h-11",
                onclick: move |_| {
                    windows.close();
                    desk.sign_out();
                },
                Drawn {
                    shape: shapes::SIGN_OUT,
                    size: 18,
                    line: 1.6,
                    class: "flex-shrink-0",
                }
                {texts.get("settings:nav.logOut")}
            }
            if let Some(info) = info() {
                div { class: "flex px-[18px] pt-1.5", SourceLink { info } }
            }
        }
    };
    rsx! {
        SettingsFrame {
            card,
            groups: groups(standing.unwrap_or_default(), texts, &instance),
            open,
            foot,
            onclose: move |()| windows.close(),
            match open() {
                SettingsTab::Instance => rsx! {
                    instance::Part { open: section() }
                },
                tab => rsx! {
                    SettingsPage { tab }
                },
            }
        }
    }
}

/// What can be set on one page. That of the server has [parts](instance::Part).
#[component]
pub(crate) fn SettingsPage(tab: SettingsTab) -> Element {
    let is_page = use_host().only_server().is_some();
    match tab {
        SettingsTab::Account => rsx! {
            account::Account {}
        },
        SettingsTab::Appearance => rsx! {
            appearance::Appearance {}
        },
        SettingsTab::Voice => rsx! {
            voice::Voice {}
        },
        SettingsTab::Notifications => rsx! {
            notifications::Notifications {}
        },
        SettingsTab::Privacy => rsx! {
            privacy::Privacy {}
        },
        SettingsTab::Stickers => rsx! {
            stickers::Stickers {}
        },
        SettingsTab::Keybinds => rsx! {
            keybinds::Keybinds {}
        },
        // Whoever reads this in a browser is offered the app.
        SettingsTab::Desktop if is_page => rsx! {
            downloads::Downloads {}
        },
        SettingsTab::Desktop => rsx! {
            desktop::Desktop {}
        },
        SettingsTab::Android => rsx! {
            android::Android {}
        },
        SettingsTab::Developer => rsx! {
            developer::Developer {}
        },
        SettingsTab::Bots => rsx! {
            bots::Bots {}
        },
        SettingsTab::Terms => rsx! {
            terms::TermsPage {}
        },
        SettingsTab::Instance => rsx! {},
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_for_admins_and_programmers_are_not_there_for_others() {
        let nobody = Standing::default();
        let admin = Standing {
            is_admin: true,
            ..nobody
        };
        let programmer = Standing {
            writes_programs: true,
            ..nobody
        };
        assert!(!SettingsTab::Instance.is_there(programmer));
        assert!(!SettingsTab::Bots.is_there(admin));
        assert!(SettingsTab::Account.is_there(nobody));
        assert!(SettingsTab::Instance.is_there(admin));
        assert!(SettingsTab::Bots.is_there(programmer));
    }

    #[test]
    fn every_page_stands_in_one_group_and_a_group_without_pages_is_gone() {
        let everything = Standing {
            is_admin: true,
            writes_programs: true,
            is_android: false,
        };
        let count = |standing| {
            let groups = SettingsTab::groups(standing);
            let pages: usize = groups.iter().map(|(_, tabs)| tabs.len()).sum();
            (groups.len(), pages)
        };

        assert_eq!(count(everything), (4, 12));
        assert_eq!(count(Standing::default()), (3, 10));
    }

    #[test]
    fn a_phone_has_a_page_of_its_own_instead_of_that_of_a_computer() {
        for is_android in [false, true] {
            let standing = Standing {
                is_android,
                ..Standing::default()
            };
            assert_eq!(SettingsTab::Android.is_there(standing), is_android);
            assert_eq!(SettingsTab::Desktop.is_there(standing), !is_android);
            assert_eq!(SettingsTab::Notifications.is_there(standing), !is_android);
        }
    }
}
