use dioxus::prelude::*;
use veyvox_client::api::Answer;
use veyvox_domain::ids::SpaceId;
use veyvox_protocol::{Patch, spaces::ChangeSpace};

use super::use_change;
use crate::{
    account::use_view,
    parts::{Tone, use_toasts},
    texts::use_texts,
    windows::space_parts::{
        Banner, Colors, Cut, Failed, Field, FieldLabel, PageTitle, SavePill, SmallTitle,
        SpacePicture, use_chooser,
    },
};

/// How long a name can be that is sent. The server says if it is too long for it.
const NAME_MOST: usize = 100;
/// The longest side of a banner.
const BANNER_SIDE: u32 = 1280;

/// How a space is shown everywhere.
#[derive(Debug, Clone, PartialEq, Default)]
struct Look {
    name: String,
    icon: Option<String>,
    banner: Option<String>,
    color: Option<String>,
}

/// What of that somebody changed. The rest follows what others change.
#[derive(Debug, Clone, PartialEq, Default)]
struct Draft {
    name: Option<String>,
    icon: Patch<String>,
    banner: Patch<String>,
    color: Option<String>,
}

impl Draft {
    fn over(&self, saved: &Look) -> Look {
        Look {
            name: self.name.clone().unwrap_or_else(|| saved.name.clone()),
            icon: self.icon.clone().apply(saved.icon.clone()),
            banner: self.banner.clone().apply(saved.banner.clone()),
            color: self.color.clone().or_else(|| saved.color.clone()),
        }
    }

    /// What has to be sent, if anything is different.
    fn change(&self, saved: &Look) -> Option<ChangeSpace> {
        let next = self.over(saved);
        let name = next.name.trim();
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
    let remove = "text-xs text-txt-tertiary hover:text-txt-danger transition-colors";
    rsx! {
        section { class: "space-y-5",
            PageTitle { text: texts.get("spaces:settings.nav.tabs.overview") }
            div {
                SmallTitle { text: texts.get("spaces:settings.overview.identity"), gap: "mb-2" }
                div { class: "rounded-lg bg-tint/[0.02] p-4 space-y-4",
                    div {
                        FieldLabel { text: texts.get("spaces:settings.overview.iconLabel") }
                        div { class: "flex items-center gap-3",
                            SpacePicture {
                                picture: shown.icon.clone(),
                                name: saved.name,
                                id: "{space}",
                                color: shown.color.clone(),
                                size: 64,
                                is_busy: icon.is_busy(),
                                is_off: !can_manage,
                                onpress: move |()| icon.choose(),
                            }
                            if can_manage && shown.icon.is_some() {
                                button {
                                    r#type: "button",
                                    class: "{remove}",
                                    onclick: move |_| draft.write().icon = Patch::Clear,
                                    {texts.get("common:actions.remove")}
                                }
                            }
                        }
                    }
                    div {
                        FieldLabel { text: texts.get("spaces:settings.overview.colorLabel") }
                        Colors {
                            chosen: shown.color.clone(),
                            is_off: !can_manage,
                            onchoose: move |name: &'static str| draft.write().color = Some(name.to_owned()),
                        }
                    }
                    div {
                        FieldLabel { text: texts.get("spaces:settings.overview.bannerLabel") }
                        div { class: "flex flex-col gap-2",
                            Banner {
                                picture: shown.banner.clone(),
                                name: texts.get("spaces:settings.overview.bannerAlt"),
                                is_busy: banner.is_busy(),
                                is_off: !can_manage,
                                onpress: move |()| banner.choose(),
                            }
                            if can_manage && shown.banner.is_some() {
                                button {
                                    r#type: "button",
                                    class: "{remove} self-start",
                                    onclick: move |_| draft.write().banner = Patch::Clear,
                                    {texts.get("spaces:settings.overview.removeBanner")}
                                }
                            }
                        }
                    }
                    div {
                        FieldLabel { text: texts.get("spaces:settings.overview.nameLabel") }
                        Field {
                            text: shown.name.clone(),
                            name: texts.get("spaces:settings.overview.nameLabel"),
                            most: NAME_MOST,
                            is_off: !can_manage,
                            onchange: move |text| draft.write().name = Some(text),
                        }
                    }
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
        }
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
