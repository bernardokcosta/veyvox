use dioxus::prelude::*;
use veyvox_domain::ids::SpaceId;
use veyvox_protocol::soundboard::{
    MAX_SOUND_SECONDS, MAX_SOUNDS, MIN_SOUND_SECONDS, SoundboardSettings,
};

use crate::{
    parts::{NumberField, Toggle},
    soundboard::{SoundLibrary, use_board},
    tasks::Keeper,
    texts::use_texts,
};

#[expect(clippy::cast_precision_loss, reason = "it is 100")]
const MOST_SOUNDS: f64 = MAX_SOUNDS as f64;
const ROW: &str = "flex items-center justify-between gap-3 text-sm text-txt-secondary";

/// What somebody wants to allow. A field can be empty for a while.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Draft {
    is_enabled: bool,
    takes_from_members: bool,
    seconds: Option<f64>,
    sounds: Option<f64>,
}

impl Draft {
    fn of(settings: SoundboardSettings) -> Self {
        #[expect(clippy::cast_precision_loss, reason = "it is at most 100")]
        let sounds = settings.max_sounds as f64;
        Self {
            is_enabled: settings.enabled,
            takes_from_members: settings.allow_member_uploads,
            seconds: Some(settings.max_duration_seconds),
            sounds: Some(sounds),
        }
    }

    /// Nothing if the server would not take it.
    fn settings(self) -> Option<SoundboardSettings> {
        let seconds = self
            .seconds
            .filter(|it| (MIN_SOUND_SECONDS..=MAX_SOUND_SECONDS).contains(it))?;
        let sounds = self
            .sounds
            .filter(|it| (1.0..=MOST_SOUNDS).contains(it) && it.fract() == 0.0)?;
        #[expect(clippy::cast_possible_truncation, reason = "it is whole and small")]
        let max_sounds = sounds as i64;
        Some(SoundboardSettings {
            enabled: self.is_enabled,
            allow_member_uploads: self.takes_from_members,
            max_duration_seconds: seconds,
            max_sounds,
        })
    }
}

/// What a space allows of sounds, and its sounds.
#[component]
pub(super) fn Soundboard(space: SpaceId) -> Element {
    let texts = use_texts();
    let board = use_board();
    let known = board.settings_of(space);
    rsx! {
        div { class: "space-y-6",
            h2 { class: "text-xl font-semibold text-txt-primary", {texts.get("voice:soundboard.title")} }
            if let Some(known) = known {
                Limits { space, known }
            }
            // It says when there is nothing yet, or why.
            SoundLibrary { space }
        }
    }
}

#[component]
fn Limits(space: SpaceId, known: ReadSignal<SoundboardSettings>) -> Element {
    let texts = use_texts();
    let board = use_board();
    let keeper = use_hook(Keeper::here);
    // Nothing while nobody changed anything.
    let mut changed = use_signal(|| None::<Draft>);
    let draft = use_memo(move || changed().unwrap_or_else(|| Draft::of(known())));
    let mut is_saving = use_signal(|| false);
    let mut problem = use_signal(|| None::<String>);
    let mut change = move |change: &dyn Fn(&mut Draft)| {
        let mut next = *draft.peek();
        change(&mut next);
        changed.set(Some(next));
    };
    let save = move |_| {
        let Some((settings, api)) = draft.peek().settings().zip(board.api()) else {
            return;
        };
        if is_saving() {
            return;
        }
        is_saving.set(true);
        problem.set(None);
        keeper.spawn(async move {
            match api.change_soundboard(space, settings).await {
                Ok(settings) => {
                    board.has_settings(space, settings);
                    changed.set(None);
                }
                Err(failure) => problem.set(Some(texts.failure(&failure))),
            }
            is_saving.set(false);
        });
    };
    let Draft {
        is_enabled,
        takes_from_members,
        ..
    } = draft();
    rsx! {
        div { class: "space-y-4",
            div { class: ROW,
                span { {texts.get("voice:soundboard.enabled")} }
                Toggle {
                    is_on: is_enabled,
                    is_off_limits: is_saving(),
                    name: texts.get("voice:soundboard.enabled"),
                    onchange: move |is_on| change(&|draft| draft.is_enabled = is_on),
                }
            }
            div { class: ROW,
                span { {texts.get("voice:soundboard.memberUploads")} }
                Toggle {
                    is_on: takes_from_members,
                    is_off_limits: is_saving(),
                    name: texts.get("voice:soundboard.memberUploads"),
                    onchange: move |is_on| change(&|draft| draft.takes_from_members = is_on),
                }
            }
            div { class: "text-sm text-txt-secondary",
                {texts.get("voice:soundboard.maxDuration")}
                div { class: "flex items-center gap-3 mt-2",
                    NumberField {
                        value: draft().seconds,
                        least: MIN_SOUND_SECONDS,
                        most: MAX_SOUND_SECONDS,
                        step: 0.1,
                        name: texts.get("voice:soundboard.maxDuration"),
                        is_off_limits: is_saving(),
                        onchange: move |seconds| change(&|draft| draft.seconds = seconds),
                    }
                    span { class: "text-txt-tertiary", {texts.get("voice:soundboard.maxDurationHint")} }
                }
            }
            div { class: "text-sm text-txt-secondary",
                {texts.get("voice:soundboard.maxSounds")}
                div { class: "mt-2",
                    NumberField {
                        value: draft().sounds,
                        least: 1.0,
                        most: MOST_SOUNDS,
                        step: 1.0,
                        name: texts.get("voice:soundboard.maxSounds"),
                        is_off_limits: is_saving(),
                        onchange: move |sounds| change(&|draft| draft.sounds = sounds),
                    }
                }
            }
            p { class: "text-xs text-txt-tertiary", {texts.get("voice:soundboard.policyHint")} }
            if let Some(problem) = problem() {
                p { role: "alert", class: "text-sm text-accent-rose", {problem} }
            }
            if changed.read().is_some() {
                div { class: "flex gap-3",
                    button {
                        r#type: "button",
                        disabled: is_saving() || draft().settings().is_none(),
                        class: "bg-accent-primary text-white px-4 py-2 rounded-lg disabled:opacity-40 touch:min-h-10",
                        onclick: save,
                        {texts.get(if is_saving() { "common:states.loading" } else { "common:actions.save" })}
                    }
                    button {
                        r#type: "button",
                        disabled: is_saving(),
                        class: "text-txt-tertiary",
                        onclick: move |_| changed.set(None),
                        {texts.get("common:actions.cancel")}
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[test]
    fn what_a_space_allows_stays_the_same_in_the_form() {
        let settings = SoundboardSettings::default();
        assert_eq!(Draft::of(settings).settings(), Some(settings));
    }

    #[rstest]
    #[case(None, Some(5.0))]
    #[case(Some(0.05), Some(5.0))]
    #[case(Some(30.5), Some(5.0))]
    #[case(Some(5.0), None)]
    #[case(Some(5.0), Some(0.0))]
    #[case(Some(5.0), Some(2.5))]
    #[case(Some(5.0), Some(101.0))]
    fn what_the_server_would_refuse_is_not_sent(
        #[case] seconds: Option<f64>,
        #[case] sounds: Option<f64>,
    ) {
        let draft = Draft {
            seconds,
            sounds,
            ..Draft::of(SoundboardSettings::default())
        };
        assert_eq!(draft.settings(), None);
    }
}
