//! What somebody wants to be told about in a space or a channel.

use dioxus::prelude::*;
use veyvox_client::world::alerts::is_muted;
use veyvox_domain::ids::{ConversationId, SpaceId};
use veyvox_locale::DateStyle;
use veyvox_protocol::{
    NotificationLevel, NotificationSetting, ServerEvent,
    channels::{EditNotifications, MuteFor},
};

use super::use_windows;
use crate::{
    account::{use_api, use_view},
    clock::use_seconds,
    desk::use_desk,
    host::now_ms,
    layers::{Dialog, Width},
    parts::{Toggle, use_toasts},
    texts::{Texts, use_texts},
};

const TITLE: &str =
    "px-1 pb-1.5 text-[11px] font-semibold uppercase tracking-[0.06em] text-txt-tertiary";

/// The window for a space, or for one of its channels.
#[component]
pub(super) fn Notifications(
    space: SpaceId,
    #[props(!optional)] channel: Option<ConversationId>,
) -> Element {
    let texts = use_texts();
    let windows = use_windows();
    let name = use_view(move |world| {
        let space = world.space(space)?;
        Some(match channel {
            Some(channel) => space.channels.get(&channel)?.name.clone(),
            None => space.space.name.clone(),
        })
    });
    let name = name.flatten();
    let is_gone = name.is_none();
    use_effect(use_reactive!(|is_gone| {
        if is_gone {
            windows.close();
        }
    }));
    let Some(name) = name else {
        return rsx! {};
    };
    let title = match channel {
        Some(_) => texts.fill("spaces:notifications.channelTitle", &[("channel", &name)]),
        None => texts.fill("spaces:notifications.spaceTitle", &[("space", &name)]),
    };
    rsx! {
        Dialog { title, width: Width::Narrow, onclose: move |()| windows.close(),
            NotificationControls { space, channel }
        }
    }
}

const fn level_name(level: NotificationLevel) -> &'static str {
    match level {
        NotificationLevel::All => "spaces:notifications.level.all",
        NotificationLevel::Mentions => "spaces:notifications.level.mentions",
        NotificationLevel::Nothing => "spaces:notifications.level.nothing",
    }
}

const LEVELS: [NotificationLevel; 3] = [
    NotificationLevel::All,
    NotificationLevel::Mentions,
    NotificationLevel::Nothing,
];

const MUTES: [(MuteFor, &str); 4] = [
    (MuteFor::Hour, "spaces:notifications.mute.oneHour"),
    (MuteFor::EightHours, "spaces:notifications.mute.eightHours"),
    (MuteFor::Day, "spaces:notifications.mute.oneDay"),
    (MuteFor::Ever, "spaces:notifications.mute.indefinite"),
];

/// The levels that can be chosen, with their names. `None` leaves it to the space.
fn choices(
    channel: Option<ConversationId>,
    of_space: NotificationLevel,
    texts: Texts,
) -> Vec<(Option<NotificationLevel>, String)> {
    let inherited = channel.map(|_| {
        let level = texts.get(level_name(of_space));
        let text = texts.fill("spaces:notifications.level.inherit", &[("level", &level)]);
        (None, text)
    });
    let levels = LEVELS.map(|level| (Some(level), texts.get(level_name(level))));
    inherited.into_iter().chain(levels).collect()
}

/// What there is to choose, for a space or for one of its channels.
#[component]
pub(crate) fn NotificationControls(
    space: SpaceId,
    #[props(!optional)] channel: Option<ConversationId>,
) -> Element {
    let texts = use_texts();
    let toasts = use_toasts();
    let api = use_api();
    let desk = use_desk();
    let mut is_busy = use_signal(|| false);
    let settings = use_view(move |world| {
        let setting = |channel| world.notification_setting(space, channel).cloned();
        (setting(channel), setting(None))
    });
    let (own, of_space) = settings.unwrap_or_default();
    // It ends by itself.
    let now = use_seconds(own.as_ref().is_some_and(|own| own.muted));
    let save = use_callback(move |change: EditNotifications| {
        let Some(api) = api.peek().clone().filter(|_| !is_busy()) else {
            return;
        };
        is_busy.set(true);
        spawn(async move {
            match api.change_notifications(space, channel, &change).await {
                Ok(setting) => {
                    desk.change(|world| {
                        world.apply(ServerEvent::NotificationSettingsUpdated { setting })
                    });
                }
                Err(failure) => toasts.warn(texts.failure(&failure)),
            }
            is_busy.set(false);
        });
    });
    let level_of_space = of_space.as_ref().and_then(|setting| setting.level);
    let level_of_space = level_of_space.unwrap_or_default();
    let chosen = match channel {
        Some(_) => own.as_ref().and_then(|setting| setting.level),
        None => Some(level_of_space),
    };
    let is_space_muted =
        channel.is_some() && of_space.is_some_and(|setting| is_muted(&setting, now));
    rsx! {
        div { class: "flex flex-col gap-3",
            div {
                div { class: "{TITLE}", {texts.get("spaces:notifications.levelHeading")} }
                div { class: "flex flex-col gap-[2px]", role: "radiogroup",
                    for (level , label) in choices(channel, level_of_space, texts) {
                        LevelRow {
                            key: "{label}",
                            label,
                            is_on: level == chosen,
                            is_off: is_busy(),
                            onchoose: move |()| {
                                if level != chosen {
                                    save.call(EditNotifications { level: level.into(), ..EditNotifications::default() });
                                }
                            },
                        }
                    }
                }
            }
            Rule {}
            div {
                div { class: "{TITLE}", {texts.get("spaces:notifications.muteHeading")} }
                Mute {
                    muted: own.clone().filter(|own| is_muted(own, now)),
                    is_off: is_busy(),
                    onchange: move |mute: Option<MuteFor>| {
                        save.call(EditNotifications { mute: mute.into(), ..EditNotifications::default() });
                    },
                }
                if is_space_muted {
                    p { class: "px-2.5 pt-1.5 text-[12px] text-accent-amber", {texts.get("spaces:notifications.spaceMuted")} }
                }
            }
            if channel.is_none() {
                Rule {}
                Masses {
                    everyone: own.as_ref().and_then(|own| own.suppress_everyone).unwrap_or_default(),
                    roles: own.as_ref().and_then(|own| own.suppress_roles).unwrap_or_default(),
                    is_off: is_busy(),
                    onchange: save,
                }
            }
            p { class: "px-1 text-[12px] text-txt-tertiary", {texts.get("spaces:notifications.dmNote")} }
        }
    }
}

#[component]
fn Rule() -> Element {
    rsx! {
        div { class: "h-px bg-glass-border" }
    }
}

#[component]
fn LevelRow(label: String, is_on: bool, is_off: bool, onchoose: Callback<()>) -> Element {
    let color = if is_on {
        "text-txt-primary bg-interactive-selected"
    } else {
        "text-txt-secondary hover:text-txt-primary hover:bg-interactive-hover"
    };
    rsx! {
        button {
            r#type: "button",
            role: "radio",
            "aria-checked": "{is_on}",
            disabled: is_off,
            class: "w-full flex items-center gap-2.5 px-2.5 h-9 rounded-[6px] text-left text-[14px] transition-colors disabled:opacity-60 {color} touch:h-10",
            onclick: move |_| onchoose.call(()),
            span {
                class: "w-4 h-4 rounded-full border-2 flex items-center justify-center flex-shrink-0 transition-colors",
                class: if is_on { "border-accent-primary" } else { "border-txt-tertiary" },
                if is_on {
                    span { class: "w-2 h-2 rounded-full bg-accent-primary" }
                }
            }
            span { class: "truncate", {label} }
        }
    }
}

/// Starts being silent for some time, or ends it.
#[component]
fn Mute(
    /// Why it is silent.
    #[props(!optional)]
    muted: Option<NotificationSetting>,
    is_off: bool,
    onchange: Callback<Option<MuteFor>>,
) -> Element {
    let texts = use_texts();
    let Some(muted) = muted else {
        return rsx! {
            div { class: "grid grid-cols-2 gap-1",
                for (time , label) in MUTES {
                    button {
                        key: "{label}",
                        r#type: "button",
                        disabled: is_off,
                        class: "px-2.5 h-8 rounded-[6px] text-left text-[13px] text-txt-secondary hover:text-txt-primary hover:bg-interactive-hover transition-colors truncate disabled:opacity-60 touch:h-10",
                        onclick: move |_| onchange.call(Some(time)),
                        {texts.get(label)}
                    }
                }
            }
        };
    };
    let text = match muted.muted_until {
        None => texts.get("spaces:notifications.mutedIndefinitely"),
        Some(until) => {
            let is_today = texts.is_same_day(now_ms(), until);
            let style = if is_today {
                DateStyle::Time
            } else {
                DateStyle::DateTime
            };
            let time = texts.date(until, style);
            texts.fill("spaces:notifications.mutedUntil", &[("time", &time)])
        }
    };
    rsx! {
        div { class: "flex items-center justify-between gap-3 px-2.5 py-1.5",
            span { class: "text-[13px] text-txt-secondary min-w-0", {text} }
            button {
                r#type: "button",
                disabled: is_off,
                class: "flex-shrink-0 px-3 h-8 rounded-[6px] text-[13px] font-medium text-txt-primary bg-interactive-hover hover:bg-interactive-active transition-colors disabled:opacity-60 touch:h-10",
                onclick: move |_| onchange.call(None),
                {texts.get("spaces:notifications.unmute")}
            }
        }
    }
}

/// Mentions of many people at once.
#[component]
fn Masses(
    everyone: bool,
    roles: bool,
    is_off: bool,
    onchange: Callback<EditNotifications>,
) -> Element {
    let texts = use_texts();
    let row = move |label: &str, is_on: bool, change: fn(bool) -> EditNotifications| {
        rsx! {
            div { class: "flex items-center justify-between gap-3 px-2.5 h-9",
                span { class: "text-[14px] text-txt-secondary min-w-0 truncate", {texts.get(label)} }
                Toggle {
                    is_on,
                    is_off_limits: is_off,
                    name: texts.get(label),
                    onchange: move |is_on| onchange.call(change(is_on)),
                }
            }
        }
    };
    rsx! {
        div {
            div { class: "{TITLE}", {texts.get("spaces:notifications.massHeading")} }
            {row("spaces:notifications.suppressEveryone", everyone, |is_on| EditNotifications {
                suppress_everyone: Some(is_on),
                ..EditNotifications::default()
            })}
            {row("spaces:notifications.suppressRoles", roles, |is_on| EditNotifications {
                suppress_roles: Some(is_on),
                ..EditNotifications::default()
            })}
            p { class: "px-2.5 pt-1 text-[12px] text-txt-tertiary", {texts.get("spaces:notifications.massNote")} }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case(false, None, false)]
    #[case(true, None, true)]
    #[case(true, Some(11), true)]
    #[case(true, Some(10), false)]
    fn a_space_is_quiet_until_its_time_is_over(
        #[case] muted: bool,
        #[case] muted_until: Option<i64>,
        #[case] expected: bool,
    ) {
        let setting = NotificationSetting {
            space_id: SpaceId::new(1),
            channel_id: None,
            level: None,
            muted,
            muted_until,
            suppress_everyone: None,
            suppress_roles: None,
            updated_at: 0,
        };
        assert_eq!(is_muted(&setting, 10), expected);
    }
}
