//! The addresses through which other apps write in a channel.

use dioxus::prelude::*;
use veyvox_client::api::{Answer, Api};
use veyvox_domain::ids::ConversationId;
use veyvox_locale::DateStyle;
use veyvox_protocol::{
    Patch,
    webhooks::{ChangeWebhook, IssuedWebhook, MAX_WEBHOOKS, Webhook},
};

use crate::{
    account::use_api,
    host::use_host,
    layers::{Confirm, Danger},
    parts::Avatar,
    texts::use_texts,
    windows::space_parts::{Cut, Field, use_chooser},
};

const NAME_MOST: usize = 80;
const BUTTON: &str = "px-3 py-1.5 rounded-md text-sm bg-interactive-selected text-txt-primary hover:bg-interactive-hover transition-colors disabled:opacity-50 touch:min-h-10";
const QUIET: &str = "px-3 py-1.5 rounded-md text-sm text-txt-tertiary hover:text-txt-secondary hover:bg-interactive-hover transition-colors disabled:opacity-50 touch:min-h-10";
const DANGER: &str = "px-3 py-1.5 rounded-md text-sm text-txt-danger hover:bg-accent-rose/10 transition-colors disabled:opacity-50 touch:min-h-10";
const CARD: &str = "rounded-lg bg-tint/[0.03] border border-tint/[0.04] p-3.5";

/// What is asked once more before it is done.
#[derive(Debug, Clone, PartialEq)]
enum Question {
    /// The addresses stop working, and there are new ones.
    Rotate(Webhook),
    Delete(Webhook),
}

/// What somebody wants to do.
#[derive(Debug, Clone)]
enum Act {
    Create(String),
    Change(Webhook, ChangeWebhook),
    Rotate(Webhook),
    Delete(Webhook),
}

/// What there is afterwards.
enum Outcome {
    Issued(IssuedWebhook),
    Changed(Webhook),
    Deleted(Webhook),
}

async fn act(api: &Api, channel: ConversationId, act: Act) -> Answer<Outcome> {
    Ok(match act {
        Act::Create(name) => Outcome::Issued(api.create_webhook(channel, &name).await?),
        Act::Change(webhook, change) => {
            Outcome::Changed(api.change_webhook(channel, webhook.id, &change).await?)
        }
        Act::Rotate(webhook) => Outcome::Issued(api.rotate_webhook(channel, webhook.id).await?),
        Act::Delete(webhook) => {
            api.delete_webhook(channel, webhook.id).await?;
            Outcome::Deleted(webhook)
        }
    })
}

/// Replaces the webhook, or adds it.
fn put(webhooks: &mut Vec<Webhook>, webhook: Webhook) {
    match webhooks.iter_mut().find(|known| known.id == webhook.id) {
        Some(known) => *known = webhook,
        None => webhooks.push(webhook),
    }
}

/// The page of the settings of a channel with its webhooks.
#[component]
pub(super) fn Webhooks(
    channel: ConversationId,
    /// Only who can write in the channel gives out addresses for it.
    can_issue: bool,
) -> Element {
    let texts = use_texts();
    let api = use_api();
    let chooser = use_chooser();
    let mut webhooks = use_signal(Vec::<Webhook>::new);
    let mut name = use_signal(String::new);
    let mut issued = use_signal(|| None::<IssuedWebhook>);
    let mut editing = use_signal(|| None::<(Webhook, String)>);
    let mut asking = use_signal(|| None::<Question>);
    let mut problem = use_signal(|| None::<String>);
    let mut is_busy = use_signal(|| false);
    use_future(move || async move {
        let Some(api) = api.peek().clone() else {
            return;
        };
        match api.webhooks(channel).await {
            Ok(all) => webhooks.set(all),
            Err(failure) => problem.set(Some(texts.failure(&failure))),
        }
    });
    let run = use_callback(move |wanted: Act| {
        let Some(api) = api.peek().clone().filter(|_| !is_busy()) else {
            return;
        };
        is_busy.set(true);
        problem.set(None);
        spawn(async move {
            match act(&api, channel, wanted).await {
                Ok(Outcome::Issued(new)) => {
                    put(&mut webhooks.write(), new.webhook.clone());
                    issued.set(Some(new));
                    name.set(String::new());
                }
                Ok(Outcome::Changed(webhook)) => {
                    put(&mut webhooks.write(), webhook);
                    editing.set(None);
                }
                Ok(Outcome::Deleted(gone)) => {
                    webhooks.write().retain(|webhook| webhook.id != gone.id);
                    let is_shown = issued
                        .peek()
                        .as_ref()
                        .is_some_and(|it| it.webhook.id == gone.id);
                    if is_shown {
                        issued.set(None);
                    }
                }
                Err(failure) => problem.set(Some(texts.failure(&failure))),
            }
            asking.set(None);
            is_busy.set(false);
        });
    });
    let create = use_callback(move |()| {
        let written = name.peek().trim().to_owned();
        if !written.is_empty() {
            run.call(Act::Create(written));
        }
    });
    let is_waiting = is_busy() || chooser.is_busy();
    rsx! {
        div { class: "space-y-4",
            p { class: "text-sm text-txt-tertiary", {texts.get("spaces:webhooks.description")} }
            if let Some(problem) = problem() {
                div {
                    role: "alert",
                    class: "rounded-lg bg-accent-rose/10 border border-accent-rose/20 p-3 text-sm text-txt-danger",
                    {problem}
                }
            }
            if let Some(new) = issued() {
                Addresses { issued: new, ondismiss: move |()| issued.set(None) }
            }
            if can_issue && webhooks.read().len() < MAX_WEBHOOKS {
                div { class: "{CARD} space-y-2",
                    div { class: "block text-sm text-txt-primary", {texts.get("spaces:webhooks.name")} }
                    div { class: "flex flex-wrap gap-2",
                        Field {
                            text: name(),
                            name: texts.get("spaces:webhooks.name"),
                            most: NAME_MOST,
                            class: "input-standard flex-1 min-w-0",
                            onchange: move |text| name.set(text),
                            onenter: create,
                        }
                        button {
                            r#type: "button",
                            class: BUTTON,
                            disabled: is_waiting || name.read().trim().is_empty(),
                            onclick: move |_| create.call(()),
                            {texts.get("spaces:webhooks.create")}
                        }
                    }
                }
            }
            div { role: "list", class: "space-y-3",
                for webhook in webhooks() {
                    Row {
                        key: "{webhook.id}",
                        draft: editing().filter(|(edited, _)| edited.id == webhook.id).map(|(_, name)| name),
                        is_busy: is_waiting,
                        can_issue,
                        onedit: {
                            let webhook = webhook.clone();
                            move |name: Option<String>| editing.set(name.map(|name| (webhook.clone(), name)))
                        },
                        onact: run,
                        onask: move |question| asking.set(Some(question)),
                        onpicture: move |()| chooser.choose(),
                        webhook,
                    }
                }
            }
        }
        Cut {
            chooser,
            title: texts.get("settings:account.profile.avatar.cropTitle"),
            is_round: true,
            ondone: move |picture: Option<String>| {
                let edited = editing.peek().clone();
                match (picture, edited) {
                    (Some(picture), Some((webhook, _))) => {
                        let change = ChangeWebhook { avatar: Patch::Set(picture), ..ChangeWebhook::default() };
                        run.call(Act::Change(webhook, change));
                    }
                    (None, _) => problem.set(Some(texts.get("settings:bots.avatar.uploadFailed"))),
                    (Some(_), None) => {}
                }
            },
        }
        if let Some(question) = asking() {
            {
                let (webhook, label, act) = match question {
                    Question::Rotate(webhook) => {
                        (webhook.clone(), "spaces:webhooks.rotate", Act::Rotate(webhook))
                    }
                    Question::Delete(webhook) => {
                        (webhook.clone(), "spaces:webhooks.remove", Act::Delete(webhook))
                    }
                };
                rsx! {
                    Confirm {
                        title: texts.get(label),
                        label: texts.get(label),
                        danger: Danger::High,
                        is_busy: is_busy(),
                        onconfirm: move |()| run.call(act.clone()),
                        onclose: move |()| asking.set(None),
                        {texts.fill("spaces:webhooks.revoke", &[("name", &webhook.name)])}
                    }
                }
            }
        }
    }
}

/// The addresses of a webhook, which are shown once.
#[component]
fn Addresses(issued: IssuedWebhook, ondismiss: Callback<()>) -> Element {
    let texts = use_texts();
    let api = use_api();
    let webhook = issued.webhook;
    let path = format!("/api/webhooks/{}/{}", webhook.id, issued.token);
    let origin = api.read().as_ref().map(|api| api.origin().clone());
    let Some(origin) = origin else {
        return rsx! {};
    };
    let discord = origin.at(&path).to_string();
    let slack = origin.at(&format!("{path}/slack")).to_string();
    rsx! {
        div { class: "{CARD} space-y-3",
            div { class: "text-sm font-medium text-txt-primary break-words", {webhook.name} }
            div { class: "text-xs text-txt-tertiary", {texts.get("spaces:webhooks.secret")} }
            Address { key: "{discord}", label: texts.get("spaces:webhooks.discord"), address: discord }
            Address { key: "{slack}", label: texts.get("spaces:webhooks.slack"), address: slack }
            button {
                r#type: "button",
                class: QUIET,
                onclick: move |_| ondismiss.call(()),
                {texts.get("settings:bots.token.dismiss")}
            }
        }
    }
}

#[component]
fn Address(label: String, address: String) -> Element {
    let texts = use_texts();
    let host = use_host();
    let mut is_copied = use_signal(|| false);
    let copy = texts.get("common:actions.copy");
    rsx! {
        div {
            div { class: "text-xs text-txt-secondary mb-1", {label.clone()} }
            div { class: "flex items-start gap-2",
                code { class: "flex-1 min-w-0 break-all rounded-md bg-surface-input p-2 text-xs text-txt-primary",
                    {address.clone()}
                }
                button {
                    r#type: "button",
                    class: BUTTON,
                    "aria-label": "{copy}: {label}",
                    onclick: move |_| {
                        host.copy(address.clone());
                        is_copied.set(true);
                    },
                    if is_copied() {
                        {texts.get("common:actions.copied")}
                    } else {
                        {copy.clone()}
                    }
                }
            }
        }
    }
}

#[component]
fn Row(
    webhook: Webhook,
    /// Its new name while it is being changed.
    #[props(!optional)]
    draft: Option<String>,
    is_busy: bool,
    can_issue: bool,
    onedit: Callback<Option<String>>,
    onact: Callback<Act>,
    onask: Callback<Question>,
    onpicture: Callback<()>,
) -> Element {
    let texts = use_texts();
    let id = webhook.id;
    let name = webhook.name.clone();
    let first = name.clone();
    let has_picture = webhook.avatar.is_some();
    let stored = use_memo(use_reactive!(|webhook| webhook));
    let is_empty = draft.as_deref().unwrap_or_default().trim().is_empty();
    let written = draft.clone().unwrap_or_default();
    let save = use_callback(move |()| {
        let name = written.trim().to_owned();
        if !is_busy && !name.is_empty() {
            let change = ChangeWebhook {
                name: Some(name),
                ..ChangeWebhook::default()
            };
            onact.call(Act::Change(stored(), change));
        }
    });
    rsx! {
        div { role: "listitem", "aria-label": name, class: "{CARD} space-y-3",
            div { class: "flex items-center gap-3",
                Avatar {
                    picture: stored().avatar,
                    name: name.clone(),
                    id: "{id}",
                    color: None::<String>,
                    size: 40,
                }
                div { class: "min-w-0 flex-1",
                    if let Some(draft) = draft.clone() {
                        Field {
                            text: draft,
                            name: texts.get("spaces:webhooks.name"),
                            most: NAME_MOST,
                            is_first: true,
                            onchange: move |text| onedit.call(Some(text)),
                            onenter: save,
                            onescape: move |()| onedit.call(None),
                        }
                    } else {
                        div { class: "text-sm font-medium text-txt-primary truncate", {name.clone()} }
                        div { class: "text-xs text-txt-tertiary", {texts.date(stored().created_at, DateStyle::Medium)} }
                    }
                }
            }
            if !stored().active {
                div { class: "text-xs text-accent-amber", {texts.get("spaces:webhooks.inactive")} }
            }
            div { class: "flex flex-wrap gap-1",
                if draft.is_some() {
                    button {
                        r#type: "button",
                        class: BUTTON,
                        disabled: is_busy || is_empty,
                        onclick: move |_| save.call(()),
                        {texts.get("common:actions.save")}
                    }
                    button {
                        r#type: "button",
                        class: QUIET,
                        onclick: move |_| onedit.call(None),
                        {texts.get("common:actions.cancel")}
                    }
                    button {
                        r#type: "button",
                        class: "{QUIET} ml-auto",
                        disabled: is_busy,
                        onclick: move |_| onpicture.call(()),
                        {texts.get("settings:bots.avatar.change")}
                    }
                    if has_picture {
                        button {
                            r#type: "button",
                            class: QUIET,
                            disabled: is_busy,
                            onclick: move |_| {
                                let change = ChangeWebhook { avatar: Patch::Clear, ..ChangeWebhook::default() };
                                onact.call(Act::Change(stored(), change));
                            },
                            {texts.get("settings:bots.avatar.remove")}
                        }
                    }
                } else {
                    button {
                        r#type: "button",
                        class: QUIET,
                        disabled: is_busy,
                        onclick: move |_| onedit.call(Some(first.clone())),
                        {texts.get("common:actions.edit")}
                    }
                    if can_issue {
                        button {
                            r#type: "button",
                            class: QUIET,
                            disabled: is_busy,
                            onclick: move |_| onask.call(Question::Rotate(stored())),
                            {texts.get("spaces:webhooks.rotate")}
                        }
                    }
                    button {
                        r#type: "button",
                        class: "{DANGER} ml-auto",
                        disabled: is_busy,
                        onclick: move |_| onask.call(Question::Delete(stored())),
                        {texts.get("common:actions.delete")}
                    }
                }
            }
        }
    }
}
