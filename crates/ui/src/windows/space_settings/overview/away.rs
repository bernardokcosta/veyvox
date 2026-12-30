use dioxus::prelude::*;
use veyvox_client::api::Answer;
use veyvox_domain::ids::{ConversationId, SpaceId};
use veyvox_protocol::{
    ChannelKind, Patch,
    spaces::{AFK_TIMEOUTS, ChangeSpace},
};

use super::use_change;
use crate::{
    account::use_view,
    parts::Select,
    texts::use_texts,
    windows::space_parts::{FieldLabel, PageTitle},
};

const MINUTE: i64 = 60;

/// Where those are moved who say nothing for a while, and when.
#[component]
pub(super) fn Away(space: SpaceId) -> Element {
    let texts = use_texts();
    let save_it = use_change(space);
    // `None`: as it is saved.
    let mut channel = use_signal(|| None::<Option<ConversationId>>);
    let mut timeout = use_signal(|| None::<i64>);
    let mut problem = use_signal(|| None::<String>);
    let mut is_busy = use_signal(|| false);
    let saved = use_view(move |world| {
        let space = world.space(space)?;
        let voices = space
            .sections()
            .into_iter()
            .flat_map(|section| section.channels);
        let voices = voices.filter(|channel| channel.kind == ChannelKind::Voice);
        let voices: Vec<_> = voices
            .map(|channel| (Some(channel.id), channel.name.clone()))
            .collect();
        let now = (space.space.afk_channel_id, space.space.afk_timeout_seconds);
        Some((now, voices))
    });
    let Some(((saved_channel, saved_timeout), voices)) = saved.flatten() else {
        return rsx! {};
    };
    let next_channel = channel().unwrap_or(saved_channel);
    let next_timeout = timeout().unwrap_or(saved_timeout);
    let is_changed = (next_channel, next_timeout) != (saved_channel, saved_timeout);
    let save = move |_| {
        if is_busy() {
            return;
        }
        is_busy.set(true);
        problem.set(None);
        let change = ChangeSpace {
            afk_channel_id: Patch::from(next_channel.map(|id| id.to_string())),
            afk_timeout_seconds: Some(next_timeout),
            ..ChangeSpace::default()
        };
        let done = Callback::new(move |answer: Answer<()>| {
            is_busy.set(false);
            match answer {
                Ok(()) => {
                    channel.set(None);
                    timeout.set(None);
                }
                Err(failure) => problem.set(Some(texts.failure(&failure))),
            }
        });
        save_it.call((change, done));
    };
    let mut channels = vec![(None, texts.get("spaces:settings.afk.disabled"))];
    channels.extend(voices);
    let minutes = texts.get("spaces:settings.afk.minutes");
    let timeouts = AFK_TIMEOUTS.map(|seconds| (seconds, format!("{} {minutes}", seconds / MINUTE)));
    rsx! {
        section { class: "space-y-3",
            div {
                PageTitle { text: texts.get("spaces:settings.afk.title") }
                p { class: "text-xs text-txt-tertiary mt-1", {texts.get("spaces:settings.afk.hint")} }
            }
            div { class: "rounded-lg bg-tint/[0.02] p-4 space-y-4",
                div {
                    FieldLabel { text: texts.get("spaces:settings.afk.channelLabel") }
                    Select {
                        value: next_channel,
                        choices: channels,
                        name: texts.get("spaces:settings.afk.channelLabel"),
                        is_off_limits: is_busy(),
                        onchange: move |id| channel.set(Some(id)),
                    }
                }
                div {
                    FieldLabel { text: texts.get("spaces:settings.afk.timeoutLabel") }
                    Select {
                        value: next_timeout,
                        choices: timeouts.to_vec(),
                        name: texts.get("spaces:settings.afk.timeoutLabel"),
                        is_off_limits: is_busy() || next_channel.is_none(),
                        onchange: move |seconds| timeout.set(Some(seconds)),
                    }
                }
            }
            if let Some(problem) = problem() {
                p { role: "alert", class: "text-sm text-accent-rose", {problem} }
            }
            if is_changed {
                div { class: "flex gap-3",
                    button {
                        r#type: "button",
                        class: "bg-accent-primary hover:bg-accent-primary/80 text-white text-sm font-medium px-4 py-2 rounded-lg transition-colors disabled:opacity-40 touch:min-h-10",
                        disabled: is_busy(),
                        onclick: save,
                        if is_busy() {
                            {texts.get("common:states.loading")}
                        } else {
                            {texts.get("common:actions.save")}
                        }
                    }
                }
            }
        }
    }
}
