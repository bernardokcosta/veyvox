//! The first page in the settings of a channel or a category.

use dioxus::prelude::*;
use veyvox_client::api::Answer;
use veyvox_domain::ids::SpaceId;
use veyvox_protocol::{Patch, channels::EditChannel};

use super::{
    NAME_MOST,
    topic::{Topic, is_too_long, normal_topic},
    voice_quality::VoiceQuality,
};
use crate::{
    parts::{Tone, shapes, use_toasts},
    texts::use_texts,
    windows::{
        permissions::{Overrides, Privacy},
        space_parts::{Failed, Field, PageTitle, Rich, SavePill, SmallTitle},
    },
};

/// What came of saving something. Whoever asked waits for it.
pub(super) type Reply = Callback<Answer<()>>;

/// What the settings are of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Text,
    Voice,
    Category,
}

impl Kind {
    /// Where its texts are.
    const fn texts(self) -> &'static str {
        match self {
            Self::Text | Self::Voice => "spaces:channel.settings",
            Self::Category => "spaces:category.settings",
        }
    }

    /// What is lost with it.
    pub(super) const fn warning(self) -> &'static str {
        match self {
            Self::Text => "spaces:channel.delete.description",
            Self::Voice => "spaces:channel.delete.descriptionVoice",
            Self::Category => "spaces:category.delete.description",
        }
    }

    pub(super) const fn shape(self) -> &'static str {
        const FOLDER: &str =
            "M10 4H4c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V8c0-1.1-.9-2-2-2h-8l-2-2z";
        match self {
            Self::Text => shapes::CHANNEL,
            Self::Voice => shapes::VOICE,
            Self::Category => FOLDER,
        }
    }

    /// A name as the server keeps it.
    fn normal_name(self, written: &str) -> String {
        match self {
            Self::Text | Self::Voice => {
                let words: Vec<_> = written.split_whitespace().collect();
                words.join("-").to_lowercase()
            }
            Self::Category => written.trim().to_owned(),
        }
    }
}

/// What can be changed here.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Look {
    pub(super) name: String,
    /// Only text channels have one.
    pub(super) topic: Option<String>,
    /// Only voice channels have one.
    pub(super) bitrate: Option<i64>,
}

/// What of that somebody changed. The rest follows what others change.
#[derive(Debug, Clone, PartialEq, Default)]
struct Draft {
    name: Option<String>,
    topic: Option<String>,
    bitrate: Option<i64>,
}

impl Draft {
    /// What has to be sent, if anything is different.
    fn change(&self, kind: Kind, saved: &Look) -> Option<EditChannel> {
        let name = self.name.as_deref();
        let name = name.filter(|name| kind.normal_name(name) != saved.name);
        let topic = self.topic.as_deref().map(normal_topic);
        let change = EditChannel {
            name: name.map(|name| name.trim().to_owned()),
            topic: topic
                .filter(|topic| *topic != saved.topic)
                .map_or(Patch::Keep, Patch::from),
            voice_bitrate_kbps: self.bitrate.filter(|next| Some(*next) != saved.bitrate),
            ..EditChannel::default()
        };
        (change != EditChannel::default()).then_some(change)
    }
}

#[component]
pub(super) fn Overview(
    kind: Kind,
    saved: Look,
    /// Whether one can change and delete it.
    can_manage: bool,
    /// Whether one can say who sees it.
    can_share: bool,
    space: SpaceId,
    overrides: Overrides,
    /// Saves it, and says what came of it. Of a category only the name can be different.
    onsave: Callback<(EditChannel, Reply)>,
    ondelete: Callback<()>,
) -> Element {
    let texts = use_texts();
    let toasts = use_toasts();
    let own = move |key: &str| texts.get(&format!("{}.{key}", kind.texts()));
    let mut draft = use_signal(Draft::default);
    let mut problem = use_signal(|| None::<String>);
    let mut is_busy = use_signal(|| false);
    let mut is_hiding = use_signal(|| false);

    let change = draft.read().change(kind, &saved).filter(|_| can_manage);
    let is_changed = change.is_some();
    let Draft {
        name,
        topic,
        bitrate,
    } = draft();
    let name = name.unwrap_or_else(|| saved.name.clone());
    let topic = topic.unwrap_or_else(|| saved.topic.clone().unwrap_or_default());
    let is_wrong = name.trim().is_empty() || is_too_long(&topic);
    let save = use_callback(move |()| {
        let is_waiting = is_busy() || is_wrong;
        let Some(change) = change.clone().filter(|_| !is_waiting) else {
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
        onsave.call((change, done));
    });
    let hide = move |is_private: bool| {
        if is_hiding() {
            return;
        }
        is_hiding.set(true);
        problem.set(None);
        spawn(async move {
            if let Err(failure) = overrides.set_private(space, is_private).await {
                problem.set(Some(texts.failure(&failure)));
            }
            is_hiding.set(false);
        });
    };
    let shown = problem().or_else(|| overrides.problem().map(|failure| texts.failure(&failure)));
    rsx! {
        div { class: "space-y-8",
            section { class: "space-y-5",
                PageTitle { text: texts.get("spaces:settings.nav.tabs.overview") }
                if can_manage {
                    div {
                        SmallTitle { text: own("nameLabel") }
                        Field {
                            text: name,
                            name: own("nameLabel"),
                            most: NAME_MOST,
                            is_off: is_busy(),
                            onchange: move |text| draft.write().name = Some(text),
                            onenter: save,
                        }
                    }
                }
                if kind == Kind::Text {
                    Topic {
                        text: topic,
                        can_edit: can_manage,
                        is_off: is_busy(),
                        onchange: move |text| draft.write().topic = Some(text),
                        onenter: save,
                    }
                }
                if let Some(bitrate) = bitrate.or(saved.bitrate) {
                    VoiceQuality {
                        chosen: bitrate,
                        is_off: !can_manage || is_busy(),
                        onchoose: move |bitrate| draft.write().bitrate = Some(bitrate),
                    }
                }
                if can_share {
                    Privacy {
                        label: own("private.label"),
                        description: own("private.description"),
                        note: own("private.note"),
                        is_private: overrides.is_private(space),
                        is_busy: is_hiding() || overrides.rows().is_none(),
                        onchange: hide,
                    }
                }
                if let Some(problem) = shown {
                    Failed { text: problem }
                }
            }
            if can_manage {
                div {
                    div { class: "text-[11px] font-semibold text-txt-danger uppercase tracking-wider mb-1.5",
                        {texts.get("common:labels.dangerZone")}
                    }
                    div { class: "card p-4",
                        p { class: "text-xs text-txt-tertiary mb-3",
                            Rich { pieces: texts.pieces(kind.warning(), &[("name", &saved.name)]) }
                        }
                        button {
                            r#type: "button",
                            class: "btn btn-danger-quiet",
                            onclick: move |_| ondelete.call(()),
                            {own("deleteButton")}
                        }
                    }
                }
            }
        }
        if is_changed {
            SavePill {
                is_busy: is_busy(),
                is_off: is_wrong,
                onsave: save,
                ondiscard: move |()| {
                    draft.set(Draft::default());
                    problem.set(None);
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn saved() -> Look {
        Look {
            name: "general-talk".to_owned(),
            topic: Some("About all".to_owned()),
            bitrate: None,
        }
    }

    #[rstest]
    #[case(Kind::Text, "  General  Talk ", "general-talk")]
    #[case(Kind::Voice, " \t ", "")]
    #[case(Kind::Category, "  Text  Channels ", "Text  Channels")]
    fn a_name_is_compared_as_the_server_keeps_it(
        #[case] kind: Kind,
        #[case] written: &str,
        #[case] name: &str,
    ) {
        assert_eq!(kind.normal_name(written), name);
    }

    #[test]
    fn only_what_is_different_is_sent() {
        let draft = Draft {
            name: Some(" News ".to_owned()),
            topic: Some("About all\r\n".to_owned()),
            bitrate: None,
        };
        let expected = EditChannel {
            name: Some("News".to_owned()),
            ..EditChannel::default()
        };
        assert_eq!(draft.change(Kind::Text, &saved()), Some(expected));
    }

    #[test]
    fn what_was_changed_back_is_no_change() {
        let draft = Draft {
            name: Some("General Talk".to_owned()),
            topic: Some(" About all".to_owned()),
            bitrate: None,
        };
        assert_eq!(draft.change(Kind::Text, &saved()), None);
    }

    #[test]
    fn a_topic_that_was_emptied_is_taken_away() {
        let draft = Draft {
            topic: Some("  ".to_owned()),
            ..Draft::default()
        };
        let change = draft.change(Kind::Text, &saved()).expect("a change");
        assert_eq!(change.topic, Patch::Clear);
    }

    #[test]
    fn another_quality_is_sent_once_it_is_another() {
        let saved = Look {
            bitrate: Some(64),
            ..Look::default()
        };
        let chosen = |bitrate| Draft {
            bitrate: Some(bitrate),
            ..Draft::default()
        };
        assert_eq!(chosen(64).change(Kind::Voice, &saved), None);
        let change = chosen(256).change(Kind::Voice, &saved).expect("a change");
        assert_eq!(change.voice_bitrate_kbps, Some(256));
    }
}
