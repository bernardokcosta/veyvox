//! The own account: how others see it, its password, and its end.

mod colors;
mod deletion;
mod draft;
mod password;
mod picture;

use dioxus::prelude::*;
use veyvox_domain::{
    accounts::{BIO_MAX, CUSTOM_STATUS_MAX, DISPLAY_NAME_MAX},
    ids::UserId,
};
use veyvox_protocol::Status;

use self::{
    colors::{NameColors, ProfileColor},
    deletion::Deletion,
    draft::Draft,
    password::Password,
    picture::Pictures,
};
use super::page::Page;
use crate::{
    account::{use_api, use_view},
    parts::{Avatar, Banner, Group, SaveBar, Select, TextField, Tone, status_text, use_toasts},
    texts::use_texts,
};

/// The own account.
#[component]
pub(super) fn Account() -> Element {
    let texts = use_texts();
    let me = use_view(|world| {
        let me = world.me();
        (me.id, me.username.clone(), Draft::of(me))
    });
    let Some((id, username, saved)) = me else {
        return rsx! {};
    };
    rsx! {
        Page { title: texts.get("settings:account.title"),
            Profile { id, username: username.clone(), saved }
            Password {}
            Danger { username }
        }
    }
}

/// How others see the account. It is changed all at once.
#[component]
fn Profile(id: UserId, username: String, saved: Draft) -> Element {
    let texts = use_texts();
    let toasts = use_toasts();
    let api = use_api();
    let mut draft = use_signal(|| saved.clone());
    let mut problem = use_signal(|| None::<String>);
    let mut is_saving = use_signal(|| false);
    // How many pictures are on their way.
    let sending = use_signal(|| 0_u8);

    // It changed on another device, or here: what is in the form is older.
    use_effect(use_reactive!(|saved| draft.set(saved)));

    let known = saved.clone();
    let save = move |()| {
        let change = draft.peek().change(&known);
        spawn(async move {
            let Some(api) = api.peek().clone() else {
                return;
            };
            problem.set(None);
            is_saving.set(true);
            match api.change_account(&change).await {
                Ok(user) => {
                    draft.set(Draft::of(&user));
                    toasts.show(Tone::Success, texts.get("settings:account.save.updated"));
                }
                Err(failure) => problem.set(Some(texts.failure(&failure))),
            }
            is_saving.set(false);
        });
    };
    let is_changed = *draft.read() != saved;
    rsx! {
        div {
            Title { text: texts.get("settings:account.profile.sectionTitle") }
            Preview { id, username: username.clone(), draft: draft() }
            div { class: "rounded-lg bg-tint/[0.03] border border-tint/[0.04] p-3.5 space-y-4",
                Pictures { id, username, draft, sending, problem }
                NameColors { draft }
                ProfileColor { draft }
                Bio { draft }
            }
        }
        Details { draft }
        if let Some(problem) = problem() {
            div {
                role: "alert",
                class: "p-2 bg-accent-rose/10 border border-accent-rose/30 rounded text-txt-danger text-sm",
                {problem}
            }
        }
        if is_changed {
            SaveBar {
                is_busy: is_saving(),
                is_off_limits: sending() > 0,
                onsave: save,
                onreset: move |()| {
                    draft.set(saved.clone());
                    problem.set(None);
                },
            }
        }
    }
}

#[component]
fn Title(text: String) -> Element {
    rsx! {
        div { class: "text-[11px] font-semibold text-txt-tertiary uppercase tracking-wider mb-1.5", {text} }
    }
}

/// What a field is for, above it.
#[component]
fn Label(text: String) -> Element {
    rsx! {
        div { class: "block text-xs text-txt-secondary mb-1.5", {text} }
    }
}

/// The name that is shown for what is in the form.
fn shown_name(draft: &Draft, username: &str) -> String {
    let name = draft.display_name.trim();
    let name = if name.is_empty() { username } else { name };
    name.to_owned()
}

/// How the profile is going to look.
#[component]
fn Preview(id: UserId, username: String, draft: Draft) -> Element {
    let name = shown_name(&draft, &username);
    let bio = draft.bio.trim();
    rsx! {
        div { class: "rounded-lg overflow-hidden border border-tint/[0.06] mb-4 bg-surface-channel",
            Banner {
                picture: draft.banner.clone(),
                id: id.to_string(),
                accent: draft.accent.clone(),
                color: draft.color.clone(),
                class: "h-[80px] w-full block",
            }
            div { class: "px-4 pb-3",
                div {
                    class: "inline-flex mt-[-32px] mb-2",
                    Avatar {
                        picture: draft.avatar.clone(),
                        name: name.clone(),
                        id: id.to_string(),
                        color: draft.color.clone(),
                        size: 56,
                        ring: "rgb(var(--bg-channel))",
                    }
                }
                div { class: "font-semibold text-[15px] leading-tight text-txt-primary", {name} }
                div { class: "text-[12px] text-txt-tertiary", dir: "ltr", "@{username}" }
                if !bio.is_empty() {
                    div { class: "text-[12px] text-txt-secondary mt-1.5 whitespace-pre-wrap break-words line-clamp-3",
                        {bio}
                    }
                }
            }
        }
    }
}

#[component]
fn Bio(draft: Signal<Draft>) -> Element {
    let texts = use_texts();
    let mut draft = draft;
    let bio = draft.read().bio.clone();
    let used = bio.encode_utf16().count();
    rsx! {
        div {
            Label { text: texts.get("settings:account.profile.bio.label") }
            div { class: "relative",
                TextField {
                    text: bio,
                    most: BIO_MAX,
                    rows: 3,
                    name: texts.get("settings:account.profile.bio.label"),
                    placeholder: texts.get("settings:account.profile.bio.placeholder"),
                    class: "input-standard w-full resize-none",
                    onchange: move |text| draft.write().bio = text,
                }
                span { class: "absolute bottom-2 right-2 text-[10px] text-txt-tertiary",
                    {texts.fill("settings:account.profile.bio.counter", &[("used", &used), ("max", &BIO_MAX)])}
                }
            }
        }
    }
}

#[component]
fn Details(draft: Signal<Draft>) -> Element {
    let texts = use_texts();
    let mut draft = draft;
    let now = draft.read().clone();
    let statuses = [Status::Online, Status::Idle, Status::Dnd]
        .map(|status| (status, texts.get(status_text(status))));
    rsx! {
        Group { title: texts.get("settings:account.details.sectionTitle"),
            div { class: "space-y-4",
                div {
                    Label { text: texts.get("settings:account.details.status.label") }
                    Select {
                        value: now.status,
                        choices: statuses.to_vec(),
                        name: texts.get("settings:account.details.status.label"),
                        onchange: move |status| draft.write().status = status,
                    }
                }
                div {
                    Label { text: texts.get("common:labels.displayName") }
                    TextField {
                        text: now.display_name,
                        most: DISPLAY_NAME_MAX,
                        name: texts.get("common:labels.displayName"),
                        onchange: move |text| draft.write().display_name = text,
                    }
                }
                div {
                    Label { text: texts.get("settings:account.details.customStatus.label") }
                    TextField {
                        text: now.custom_status,
                        most: CUSTOM_STATUS_MAX,
                        name: texts.get("settings:account.details.customStatus.label"),
                        placeholder: texts.get("settings:account.details.customStatus.placeholder"),
                        onchange: move |text| draft.write().custom_status = text,
                    }
                }
            }
        }
    }
}

/// The way to the end of the account.
#[component]
fn Danger(username: String) -> Element {
    let texts = use_texts();
    let mut is_open = use_signal(|| false);
    rsx! {
        div {
            Title { text: texts.get("common:labels.dangerZone") }
            div { class: "rounded-lg bg-accent-rose/5 border border-accent-rose/20 p-3.5",
                p { class: "text-sm text-txt-secondary mb-3", {texts.get("settings:account.danger.description")} }
                button {
                    r#type: "button",
                    class: "px-4 py-2 bg-accent-rose hover:bg-accent-rose/80 text-white text-sm font-medium rounded-lg transition-colors touch:min-h-10",
                    onclick: move |_| is_open.set(true),
                    {texts.get("settings:account.danger.deleteButton")}
                }
            }
        }
        if is_open() {
            Deletion { username, onclose: move |()| is_open.set(false) }
        }
    }
}
