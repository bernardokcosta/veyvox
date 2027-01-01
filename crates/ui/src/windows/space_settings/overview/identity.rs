use dioxus::prelude::*;
use veyvox_client::api::Answer;
use veyvox_domain::ids::SpaceId;
use veyvox_protocol::{Patch, Visibility, spaces::ChangeSpace};

use super::{access::Access, use_change};
use crate::{
    account::use_view,
    parts::{Tone, use_toasts},
    texts::use_texts,
    windows::{
        space_forms::visibility::{Who, word},
        space_parts::{
            BannerStrip, Colors, Cut, Failed, Field, IconField, PageTitle, SavePill, SmallTitle,
            SpaceCard, use_chooser,
        },
    },
};

/// How long a name can be that is sent. The server says if it is too long for it.
const NAME_MOST: usize = 100;
/// The longest side of a banner.
const BANNER_SIDE: u32 = 1280;

/// How a space is shown everywhere, and who can enter it.
#[derive(Debug, Clone, PartialEq, Default)]
struct Look {
    name: String,
    icon: Option<String>,
    banner: Option<String>,
    color: Option<String>,
    visibility: Visibility,
    description: String,
}

/// What of that somebody changed. The rest follows what others change.
#[derive(Debug, Clone, PartialEq, Default)]
struct Draft {
    name: Option<String>,
    icon: Patch<String>,
    banner: Patch<String>,
    color: Option<String>,
    visibility: Option<Visibility>,
    description: Option<String>,
}

impl Draft {
    fn over(&self, saved: &Look) -> Look {
        Look {
            name: self.name.clone().unwrap_or_else(|| saved.name.clone()),
            icon: self.icon.clone().apply(saved.icon.clone()),
            banner: self.banner.clone().apply(saved.banner.clone()),
            color: self.color.clone().or_else(|| saved.color.clone()),
            visibility: self.visibility.unwrap_or(saved.visibility),
            description: self
                .description
                .clone()
                .unwrap_or_else(|| saved.description.clone()),
        }
    }

    /// What has to be sent, if anything is different.
    fn change(&self, saved: &Look) -> Option<ChangeSpace> {
        let next = self.over(saved);
        let name = next.name.trim();
        let description = next.description.trim();
        let has_other_entry = next.visibility != saved.visibility;
        let patch = |next: Option<String>, saved: &Option<String>| {
            if next == *saved {
                Patch::Keep
            } else {
                Patch::from(next)
            }
        };
        let change = ChangeSpace {
            name: (name != saved.name).then(|| name.to_owned()),
            icon: patch(next.icon, &saved.icon),
            banner: patch(next.banner, &saved.banner),
            avatar_color: patch(next.color, &saved.color),
            visibility: has_other_entry.then(|| word(next.visibility).to_owned()),
            description: if description == saved.description {
                Patch::Keep
            } else {
                Patch::Set(description.to_owned())
            },
            ..ChangeSpace::default()
        };
        (change != ChangeSpace::default()).then_some(change)
    }
}

#[component]
pub(super) fn Identity(space: SpaceId, can_manage: bool) -> Element {
    let texts = use_texts();
    let toasts = use_toasts();
    let save_it = use_change(space);
    let icon = use_chooser();
    let banner = use_chooser();
    let mut draft = use_signal(Draft::default);
    let mut problem = use_signal(|| None::<String>);
    let mut is_busy = use_signal(|| false);
    let saved = use_view(move |world| {
        let space = &world.space(space)?.space;
        Some(Look {
            name: space.name.clone(),
            icon: space.icon.clone(),
            banner: space.banner.clone(),
            color: space.avatar_color.clone(),
            visibility: space.visibility,
            description: space.description.clone().unwrap_or_default(),
        })
    });
    let Some(saved) = saved.flatten() else {
        return rsx! {};
    };
    let shown = draft.read().over(&saved);
    let change = draft.read().change(&saved).filter(|_| can_manage);
    let save = {
        let change = change.clone();
        move |()| {
            let Some(change) = change.clone().filter(|_| !is_busy()) else {
                return;
            };
            is_busy.set(true);
            problem.set(None);
            let done = Callback::new(move |answer: Answer<()>| {
                is_busy.set(false);
                match answer {
                    Ok(()) => {
                        draft.set(Draft::default());
                        toasts.show(Tone::Success, texts.get("common:states.settingsSaved"));
                    }
                    Err(failure) => problem.set(Some(texts.failure(&failure))),
                }
            });
            save_it.call((change, done));
        }
    };
    rsx! {
        section { class: "space-y-5",
            PageTitle { text: texts.get("spaces:settings.nav.tabs.overview") }
            SpaceCard {
                strip: rsx! {
                    BannerStrip {
                        picture: shown.banner.clone(),
                        id: "{space}",
                        color: shown.color.clone(),
                        is_busy: banner.is_busy(),
                        is_off: !can_manage,
                        onpress: move |()| banner.choose(),
                        onclear: move |()| draft.write().banner = Patch::Clear,
                    }
                },
                picture: rsx! {
                    IconField {
                        picture: shown.icon.clone(),
                        name: shown.name.clone(),
                        id: "{space}",
                        color: shown.color.clone(),
                        label: texts.get("spaces:settings.overview.iconLabel"),
                        is_busy: icon.is_busy(),
                        is_off: !can_manage,
                        onpress: move |()| icon.choose(),
                        onclear: move |()| draft.write().icon = Patch::Clear,
                    }
                },
                name: shown.name.clone(),
                about: Some(shown.description.clone()),
                facts: rsx! {
                    Who { visibility: shown.visibility }
                },
                if can_manage {
                    div {
                        role: "group",
                        "aria-label": texts.get("spaces:settings.overview.colorLabel"),
                        class: "mt-3",
                        Colors {
                            chosen: shown.color.clone(),
                            onchoose: move |name: &'static str| draft.write().color = Some(name.to_owned()),
                        }
                    }
                }
            }
            if can_manage {
                div {
                    SmallTitle { text: texts.get("spaces:settings.overview.nameLabel") }
                    Field {
                        text: shown.name.clone(),
                        name: texts.get("spaces:settings.overview.nameLabel"),
                        most: NAME_MOST,
                        onchange: move |text| draft.write().name = Some(text),
                    }
                }
                Access {
                    space,
                    visibility: shown.visibility,
                    is_asking: saved.visibility == Visibility::Request,
                    description: shown.description.clone(),
                    onvisibility: move |next| draft.write().visibility = Some(next),
                    ondescription: move |text| draft.write().description = Some(text),
                }
            }
            if let Some(problem) = problem() {
                Failed { text: problem }
            }
        }
        if change.is_some() {
            SavePill {
                is_busy: is_busy(),
                is_off: icon.is_busy() || banner.is_busy() || shown.name.trim().is_empty(),
                onsave: save,
                ondiscard: move |()| {
                    draft.set(Draft::default());
                    problem.set(None);
                },
            }
        }
        Cut {
            chooser: icon,
            title: texts.get("spaces:settings.overview.cropIconTitle"),
            is_round: true,
            ondone: move |picture: Option<String>| match picture {
                Some(picture) => draft.write().icon = Patch::Set(picture),
                None => problem.set(Some(texts.get("spaces:settings.overview.iconUploadFailed"))),
            },
        }
        Cut {
            chooser: banner,
            title: texts.get("spaces:settings.overview.cropBannerTitle"),
            aspect: 16.0 / 9.0,
            most: BANNER_SIDE,
            ondone: move |picture: Option<String>| match picture {
                Some(picture) => draft.write().banner = Patch::Set(picture),
                None => problem.set(Some(texts.get("spaces:settings.overview.bannerUploadFailed"))),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved() -> Look {
        Look {
            name: "Team".to_owned(),
            icon: Some("a.webp".to_owned()),
            banner: None,
            color: Some("mint".to_owned()),
            visibility: Visibility::Private,
            description: "A team".to_owned(),
        }
    }

    #[test]
    fn who_can_enter_and_the_description_are_sent_with_the_rest() {
        let draft = Draft {
            visibility: Some(Visibility::Request),
            description: Some("  ".to_owned()),
            ..Draft::default()
        };
        let expected = ChangeSpace {
            visibility: Some("request".to_owned()),
            description: Patch::Set(String::new()),
            ..ChangeSpace::default()
        };
        assert_eq!(draft.change(&saved()), Some(expected));
    }

    #[test]
    fn only_what_is_different_is_sent() {
        let draft = Draft {
            name: Some(" Team ".to_owned()),
            icon: Patch::Clear,
            color: Some("mint".to_owned()),
            ..Draft::default()
        };
        let expected = ChangeSpace {
            icon: Patch::Clear,
            ..ChangeSpace::default()
        };
        assert_eq!(draft.change(&saved()), Some(expected));
    }

    #[test]
    fn what_was_changed_back_is_no_change() {
        let draft = Draft {
            name: Some("Team".to_owned()),
            banner: Patch::Clear,
            visibility: Some(Visibility::Private),
            description: Some("A team ".to_owned()),
            ..Draft::default()
        };
        assert_eq!(draft.change(&saved()), None);
    }

    #[test]
    fn what_somebody_did_not_touch_follows_the_others() {
        let draft = Draft {
            name: Some("Crew".to_owned()),
            ..Draft::default()
        };
        let later = Look {
            color: Some("sky".to_owned()),
            ..saved()
        };
        let shown = draft.over(&later);
        assert_eq!(
            (shown.name.as_str(), shown.color.as_deref()),
            ("Crew", Some("sky"))
        );
    }
}
