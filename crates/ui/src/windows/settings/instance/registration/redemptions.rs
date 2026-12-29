use dioxus::prelude::*;
use veyvox_locale::DateStyle;
use veyvox_protocol::admin::{InviteStatus, InviteSummary, Redemption};

use crate::{
    account::use_api,
    layers::{Dialog, OnPhone, Width},
    parts::{Icon, use_toasts},
    texts::{Texts, use_texts},
};

const PERSON: &str = "M12 12c2.21 0 4-1.79 4-4s-1.79-4-4-4-4 1.79-4 4 1.79 4 4 4zm0 2c-2.67 0-8 1.34-8 4v2h16v-2c0-2.66-5.33-4-8-4z";

/// What somebody is called now, if that is not the name they signed up with.
fn new_name(texts: Texts, redemption: &Redemption) -> Option<String> {
    if redemption.is_deleted {
        return Some(texts.get("admin:invites.redemptions.deletedUser"));
    }
    let name = redemption.current_username.clone();
    name.filter(|name| *name != redemption.registrant_username)
}

/// Who signed up with an invite.
#[component]
pub(super) fn Redemptions(invite: InviteSummary, onclose: Callback<()>) -> Element {
    let texts = use_texts();
    let toasts = use_toasts();
    let account = use_api();
    let id = invite.id;
    let mut people = use_signal(|| None::<Vec<Redemption>>);
    let mut has_failed = use_signal(|| false);
    use_future(move || async move {
        let Some(api) = account.peek().clone() else {
            return;
        };
        if let Ok(list) = api.redemptions(id).await {
            people.set(Some(list));
        } else {
            has_failed.set(true);
            toasts.warn(texts.get("admin:invites.redemptions.loadFailed"));
        }
    });
    let revoked = (invite.status == InviteStatus::Revoked).then(|| match invite.revoked_at {
        Some(at) => texts.fill(
            "admin:invites.redemptions.revokedNoticeDated",
            &[("date", &texts.date(at, DateStyle::Numeric))],
        ),
        None => texts.get("admin:invites.redemptions.revokedNotice"),
    });
    let used = u64::try_from(invite.used_count).unwrap_or_default();
    let uses = match invite.max_uses {
        Some(most) => texts.count_with(
            "admin:invites.redemptions.usesOfMax",
            used,
            &[("max", &most)],
        ),
        None => texts.count("admin:invites.redemptions.uses", used),
    };
    let nothing = if has_failed() {
        Some("admin:invites.redemptions.loadFailedInline")
    } else {
        match &*people.read() {
            None => Some("common:states.loading"),
            Some(list) if list.is_empty() => Some("admin:invites.redemptions.empty"),
            Some(_) => None,
        }
    };
    rsx! {
        Dialog {
            title: texts.fill("admin:invites.redemptions.title", &[("name", &invite.name)]),
            width: Width::Wide,
            on_phone: OnPhone::Full,
            onclose,
            div { class: "flex items-start gap-3 -mt-1 mb-4",
                div { class: "w-10 h-10 rounded-lg bg-accent-sky/15 flex items-center justify-center flex-shrink-0 text-accent-sky",
                    Icon { shape: PERSON, size: 20 }
                }
                p { class: "text-[13px] text-txt-secondary leading-snug min-w-0",
                    {texts.get("admin:invites.redemptions.description")}
                }
            }
            // Only the list below moves, so this stays in sight.
            div { class: "pb-3 space-y-3",
                if let Some(revoked) = revoked {
                    div { class: "bg-accent-rose/10 border border-accent-rose/30 rounded p-2.5 text-xs text-accent-rose leading-relaxed",
                        {revoked}
                    }
                }
                div { class: "text-sm text-txt-tertiary", {uses} }
            }
            div { class: "-mx-1 max-h-[50vh] overflow-y-auto scrollbar-thin space-y-0.5",
                if let Some(nothing) = nothing {
                    div { class: "text-sm text-txt-tertiary px-3 py-2", {texts.get(nothing)} }
                }
                for person in people().unwrap_or_default() {
                    div {
                        key: "{person.id}",
                        class: "flex items-center justify-between gap-3 py-1.5 px-3 rounded hover:bg-surface-input cursor-default",
                        span { class: "text-sm text-txt-primary truncate",
                            {person.registrant_username.clone()}
                            if let Some(name) = new_name(texts, &person) {
                                span { class: "text-txt-tertiary",
                                    " "
                                    {texts.fill("admin:invites.redemptions.now", &[("name", &name)])}
                                }
                            }
                        }
                        span { class: "text-xs text-txt-tertiary shrink-0",
                            {texts.date(person.redeemed_at, DateStyle::DateTime)}
                        }
                    }
                }
            }
        }
    }
}
