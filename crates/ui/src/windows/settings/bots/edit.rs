use dioxus::prelude::*;
use veyvox_client::files::{Outbound, upload_picture};
use veyvox_domain::{
    accounts::{ACTIVITY_NAME_MAX, BIO_MAX, DISPLAY_NAME_MAX},
    permissions::Permissions,
};
use veyvox_protocol::{
    ActivityKind, Patch,
    bots::{Bot, BotActivity, ChangeBot},
};

use super::{BUTTON, QUIET, use_workshop};
use crate::{
    host::{Wanted, use_host},
    parts::{Avatar, Crop, PermissionList, Select, TextField},
    texts::use_texts,
};

/// The longest side of the picture of a bot, in pixels.
const PICTURE: u32 = 256;

/// What a bot can be doing, with the keys of the names.
const KINDS: [(Option<ActivityKind>, &str); 5] = [
    (None, "settings:bots.status.none"),
    (
        Some(ActivityKind::Custom),
        "settings:bots.status.types.custom",
    ),
    (
        Some(ActivityKind::Playing),
        "settings:bots.status.types.playing",
    ),
    (
        Some(ActivityKind::Listening),
        "settings:bots.status.types.listening",
    ),
    (
        Some(ActivityKind::Watching),
        "settings:bots.status.types.watching",
    ),
];

/// What is in the form.
#[derive(Debug, Clone, PartialEq)]
struct Draft {
    name: String,
    bio: String,
    kind: Option<ActivityKind>,
    activity: String,
    permissions: Permissions,
}

impl Draft {
    fn of(bot: &Bot) -> Self {
        let activity = bot.activity.as_ref();
        Self {
            name: bot.shown_name().to_owned(),
            bio: bot.bio.clone().unwrap_or_default(),
            kind: activity.map(|activity| activity.kind),
            activity: activity.map_or_default(|activity| activity.name.clone()),
            permissions: bot.requested_permissions,
        }
    }

    /// Whether it can be saved. Something a bot does needs its name: without one it would
    /// be cleared, which nobody asked for.
    fn is_whole(&self) -> bool {
        !self.name.trim().is_empty() && (self.kind.is_none() || !self.activity.trim().is_empty())
    }

    fn change(&self) -> ChangeBot {
        let some = |text: &str| Some(text.trim().to_owned()).filter(|text| !text.is_empty());
        let activity = self.kind.zip(some(&self.activity));
        let activity = activity.map(|(kind, name)| BotActivity { kind, name });
        ChangeBot {
            display_name: Patch::Set(self.name.trim().to_owned()),
            bio: some(&self.bio).map_or(Patch::Clear, Patch::Set),
            activity: activity
                .and_then(|activity| serde_json::to_value(activity).ok())
                .map_or(Patch::Clear, Patch::Set),
            requested_permissions: Patch::Set(self.permissions.to_string()),
            ..ChangeBot::default()
        }
    }
}

/// Changes what a bot shows of itself, and what it asks for.
#[component]
pub(super) fn Edit(bot: Bot, onclose: Callback<()>) -> Element {
    let texts = use_texts();
    let workshop = use_workshop();
    let is_busy = (workshop.is_busy)();
    let id = bot.id;
    let mut draft = use_signal(|| Draft::of(&bot));
    let save = use_callback(move |()| {
        if !draft.peek().is_whole() || *workshop.is_busy.peek() {
            return;
        }
        let change = draft.peek().change();
        spawn(async move {
            let ask = workshop.ask(|api| async move { api.change_bot(id, &change).await });
            if let Some(bot) = ask.await {
                workshop.put(bot);
                onclose.call(());
            }
        });
    });
    let hint = texts.fill(
        "settings:bots.edit.hint",
        &[("username", &bot.username), ("max", &DISPLAY_NAME_MAX)],
    );
    let kinds = KINDS.map(|(kind, name)| (kind, texts.get(name))).to_vec();
    let now = draft.read().clone();
    let used = now.bio.encode_utf16().count();
    let is_whole = now.is_whole();
    rsx! {
        div { class: "flex items-center gap-3",
            Avatar {
                picture: bot.avatar.clone(),
                name: bot.shown_name().to_owned(),
                id: bot.id.to_string(),
                color: bot.avatar_color.clone(),
                size: 40,
            }
            div { class: "min-w-0 flex-1 space-y-1",
                TextField {
                    text: now.name,
                    most: DISPLAY_NAME_MAX,
                    name: texts.get("settings:bots.edit.nameLabel"),
                    onchange: move |text| draft.write().name = text,
                    onkeydown: move |event: KeyboardEvent| match event.key() {
                        Key::Named(NamedKey::Enter) => save.call(()),
                        Key::Named(NamedKey::Escape) => {
                            // The window stays.
                            event.stop_propagation();
                            onclose.call(());
                        }
                        _ => {}
                    },
                }
                div { class: "text-xs text-txt-tertiary", {hint} }
            }
        }
        div { class: "space-y-3",
            div {
                div { class: "block text-xs text-txt-secondary mb-1.5", {texts.get("settings:bots.edit.bioLabel")} }
                div { class: "relative",
                    TextField {
                        text: now.bio,
                        most: BIO_MAX,
                        rows: 3,
                        name: texts.get("settings:bots.edit.bioLabel"),
                        placeholder: texts.get("settings:bots.edit.bioPlaceholder"),
                        class: "input-standard w-full resize-none",
                        onchange: move |text| draft.write().bio = text,
                    }
                    span { class: "absolute bottom-2 right-2 text-[10px] text-txt-tertiary",
                        {texts.fill("settings:bots.edit.bioCounter", &[("used", &used), ("max", &BIO_MAX)])}
                    }
                }
            }
            div {
                div { class: "block text-xs text-txt-secondary mb-1.5", {texts.get("settings:bots.status.label")} }
                div { class: "flex flex-wrap gap-2",
                    Select {
                        value: now.kind,
                        choices: kinds,
                        name: texts.get("settings:bots.status.label"),
                        class: "input-standard w-44",
                        onchange: move |kind| draft.write().kind = kind,
                    }
                    TextField {
                        text: now.activity,
                        most: ACTIVITY_NAME_MAX,
                        name: texts.get("settings:bots.status.textLabel"),
                        placeholder: texts.get("settings:bots.status.placeholder"),
                        class: "input-standard flex-1 min-w-0 disabled:opacity-50",
                        is_off_limits: now.kind.is_none(),
                        onchange: move |text| draft.write().activity = text,
                    }
                }
                div { class: "text-xs text-txt-tertiary mt-1", {texts.get("settings:bots.status.hint")} }
            }
            div {
                div { class: "text-xs text-txt-secondary mb-1", {texts.get("settings:bots.permissions.label")} }
                div { class: "text-xs text-txt-tertiary mb-2", {texts.get("settings:bots.permissions.hint")} }
                div { class: "rounded-lg bg-tint/[0.02] p-3",
                    PermissionList {
                        value: now.permissions,
                        is_off_limits: is_busy,
                        onchange: move |permissions| draft.write().permissions = permissions,
                    }
                }
            }
        }
        div { class: "flex flex-wrap items-center gap-1",
            button {
                r#type: "button",
                class: BUTTON,
                disabled: is_busy || !is_whole,
                onclick: move |_| save.call(()),
                {texts.get("settings:bots.actions.save")}
            }
            button {
                r#type: "button",
                class: QUIET,
                onclick: move |_| onclose.call(()),
                {texts.get("settings:bots.actions.cancel")}
            }
            Picture { bot }
        }
    }
}

/// Changes the picture of a bot, at once.
#[component]
fn Picture(bot: Bot) -> Element {
    let texts = use_texts();
    let host = use_host();
    let workshop = use_workshop();
    let is_busy = (workshop.is_busy)();
    let mut chosen = use_signal(|| None::<Outbound>);
    let id = bot.id;
    let set = move |avatar: Patch<String>| async move {
        let change = ChangeBot {
            avatar,
            ..ChangeBot::default()
        };
        let ask = workshop.ask(|api| async move { api.change_bot(id, &change).await });
        if let Some(bot) = ask.await {
            workshop.put(bot);
        }
    };
    let upload = move |picture: Vec<u8>| async move {
        chosen.set(None);
        let Some(api) = workshop.account.peek().clone() else {
            return;
        };
        let (mut is_busy, mut problem) = (workshop.is_busy, workshop.problem);
        is_busy.set(true);
        let sent = upload_picture(&api, "avatar.webp", picture).await;
        is_busy.set(false);
        match sent {
            Ok(name) => set(Patch::Set(name)).await,
            Err(failure) => {
                tracing::warn!(%failure, "a picture was not sent");
                problem.set(Some(texts.get("settings:bots.avatar.uploadFailed")));
            }
        }
    };
    let choose = move |_| {
        let file = host.choose_file(Wanted::Picture);
        async move {
            if let Some(file) = file.await {
                chosen.set(Some(file));
            }
        }
    };
    rsx! {
        div { class: "flex flex-wrap gap-1 ml-auto",
            button {
                r#type: "button",
                class: QUIET,
                disabled: is_busy,
                onclick: choose,
                {texts.get("settings:bots.avatar.change")}
            }
            if bot.avatar.is_some() {
                button {
                    r#type: "button",
                    class: QUIET,
                    disabled: is_busy,
                    onclick: move |_| set(Patch::Clear),
                    {texts.get("settings:bots.avatar.remove")}
                }
            }
        }
        if let Some(file) = chosen() {
            Crop {
                file,
                title: texts.get("settings:bots.avatar.cropTitle"),
                is_round: true,
                most: PICTURE,
                ondone: move |picture| {
                    spawn(upload(picture));
                },
                onclose: move |()| chosen.set(None),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn draft() -> Draft {
        Draft {
            name: " Helper ".to_owned(),
            bio: "  ".to_owned(),
            kind: Some(ActivityKind::Playing),
            activity: " Chess ".to_owned(),
            permissions: Permissions::SEND_MESSAGES,
        }
    }

    #[test]
    fn texts_are_sent_without_the_blanks_around_them() {
        let change = serde_json::to_value(draft().change()).unwrap_or_default();
        assert_eq!(
            change,
            json!({
                "displayName": "Helper",
                "bio": null,
                "activity": { "type": "playing", "name": "Chess" },
                "requestedPermissions": "1024",
            })
        );
    }

    #[test]
    fn a_bot_that_does_nothing_needs_no_text_for_it() {
        let idle = Draft {
            kind: None,
            ..draft()
        };
        assert!(idle.is_whole());
        assert_eq!(idle.change().activity, Patch::Clear);
    }

    #[test]
    fn neither_a_name_nor_what_a_bot_does_can_be_blank() {
        let nameless = Draft {
            name: " ".to_owned(),
            ..draft()
        };
        let vague = Draft {
            activity: " ".to_owned(),
            ..draft()
        };
        assert!(!nameless.is_whole());
        assert!(!vague.is_whole());
    }
}
