use dioxus::prelude::*;
use veyvox_client::api::{Answer, Api};
use veyvox_protocol::admin::{InviteStatus, InviteSummary};

use super::{
    super::parts::Words,
    expiry::describe,
    form::{InviteForm, Purpose},
    redemptions::Redemptions,
};
use crate::{
    account::use_api,
    host::{now_ms, use_host},
    layers::Confirm,
    parts::{Icon, Tone, shapes::CHEVRON_DOWN, use_toasts},
    texts::use_texts,
};

/// How much of a link is shown, which is enough to tell two apart.
const SHORT_TOKEN: usize = 6;
const NOTHING: &str = "—";
const CHEVRON_RIGHT: &str = "M10 17l5-5-5-5z";

pub(super) const fn dot(status: InviteStatus) -> &'static str {
    match status {
        InviteStatus::Active => "bg-status-online",
        InviteStatus::Expired => "bg-accent-rose",
        InviteStatus::Exhausted => "bg-accent-amber",
        InviteStatus::Revoked => "bg-txt-tertiary",
    }
}

pub(super) const fn status_name(status: InviteStatus) -> &'static str {
    match status {
        InviteStatus::Active => "admin:invites.status.active",
        InviteStatus::Expired => "admin:invites.status.expired",
        InviteStatus::Exhausted => "admin:invites.status.exhausted",
        InviteStatus::Revoked => "admin:invites.status.revoked",
    }
}

const fn pill(status: InviteStatus) -> &'static str {
    match status {
        InviteStatus::Active => "",
        InviteStatus::Expired => "bg-accent-rose/15 text-accent-rose",
        InviteStatus::Exhausted => "bg-accent-amber/15 text-accent-amber",
        InviteStatus::Revoked => "bg-tint/5 text-txt-tertiary",
    }
}

/// Whether four of five uses are gone.
fn is_nearly_used_up(invite: &InviteSummary) -> bool {
    let most = invite.max_uses.filter(|most| *most > 0);
    most.is_some_and(|most| invite.used_count * 5 >= most * 4)
}

/// When an invite that is over came to its end.
const fn ended_at(invite: &InviteSummary) -> (&'static str, Option<i64>) {
    match invite.status {
        InviteStatus::Expired => ("admin:invites.row.expiredAt", invite.expires_at),
        InviteStatus::Revoked => ("admin:invites.row.revokedAt", invite.revoked_at),
        // The last who used it was its end.
        InviteStatus::Active | InviteStatus::Exhausted => {
            ("admin:invites.row.exhausted", invite.last_redeemed_at)
        }
    }
}

/// What is open above the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Above {
    Edit,
    Reinstate,
    Redemptions,
    Revoke,
    Delete,
}

#[component]
pub(super) fn Row(
    invite: InviteSummary,
    is_open: bool,
    ontoggle: Callback<()>,
    /// The invite is another now, or gone.
    onchange: Callback<()>,
) -> Element {
    let texts = use_texts();
    let toasts = use_toasts();
    let host = use_host();
    let mut above = use_signal(|| None::<Above>);
    let now = now_ms();
    let is_active = invite.status == InviteStatus::Active;
    let most = invite
        .max_uses
        .map_or_else(|| "∞".to_owned(), |most| most.to_string());
    let usage = format!("{} / {most}", invite.used_count);
    let creator = invite
        .created_by_username
        .clone()
        .unwrap_or_else(|| texts.get("common:states.unknown"));
    let expiry = describe(texts, &invite, now);
    let uses = texts.fill("admin:invites.row.usage", &[("usage", &usage)]);
    let subtitle = if is_active {
        let by = texts.fill("admin:invites.row.createdBy", &[("name", &creator)]);
        texts.fill(
            "admin:invites.row.subtitleActive",
            &[("usage", &uses), ("expiry", &expiry), ("creator", &by)],
        )
    } else {
        let when = texts.ago(invite.created_at, now);
        texts.fill(
            "admin:invites.row.subtitleArchived",
            &[("usage", &uses), ("expiry", &expiry), ("when", &when)],
        )
    };
    let when = |at: Option<i64>| at.map_or_else(|| NOTHING.to_owned(), |at| texts.ago(at, now));
    let (end_label, end) = if is_active {
        ("admin:invites.row.expires", expiry)
    } else {
        let (label, at) = ended_at(&invite);
        (label, when(at))
    };
    let start = invite.token.chars().count().saturating_sub(SHORT_TOKEN);
    let token: String = invite.token.chars().skip(start).collect();
    let link = invite.url.clone();
    let copy = move |()| {
        host.copy(link.clone());
        toasts.show(Tone::Success, texts.get("admin:invites.row.copied"));
    };
    let open = use_callback(move |next: Above| above.set(Some(next)));
    let close = use_callback(move |()| above.set(None));
    let used_class = if is_nearly_used_up(&invite) {
        "text-accent-amber font-medium"
    } else {
        "text-txt-secondary"
    };
    rsx! {
        div {
            class: "bg-tint/[0.02] rounded-md transition-colors",
            class: if is_open { "border border-tint/[0.06]" },
            div {
                role: "button",
                "aria-expanded": "{is_open}",
                class: "flex items-center justify-between px-3 py-2.5 cursor-pointer hover:bg-tint/[0.02] rounded-md",
                onclick: move |_| ontoggle.call(()),
                div { class: "flex items-center gap-2.5 min-w-0",
                    div { class: "w-2 h-2 rounded-full shrink-0 {dot(invite.status)}" }
                    div { class: "min-w-0",
                        div {
                            class: "text-sm font-medium truncate text-txt-primary",
                            title: invite.name.clone(),
                            {invite.name.clone()}
                        }
                        div { class: "text-[11px] text-txt-tertiary truncate", {subtitle} }
                    }
                }
                div { class: "flex items-center gap-2 shrink-0 ml-2",
                    if !is_active {
                        span { class: "inline-flex items-center text-[10px] font-medium px-1.5 py-0.5 rounded {pill(invite.status)}",
                            {texts.get(status_name(invite.status))}
                        }
                    }
                    Icon {
                        shape: if is_open { CHEVRON_DOWN } else { CHEVRON_RIGHT },
                        size: 16,
                        class: "text-txt-tertiary",
                    }
                }
            }
            if is_open {
                div { class: "px-3 pb-3",
                    div { class: "border-t border-tint/[0.05] pt-3",
                        div { class: "grid grid-cols-3 gap-3 mb-3",
                            Fact { label: "admin:invites.row.used", value: usage, class: used_class }
                            Fact { label: end_label, value: end }
                            Fact { label: "admin:invites.row.created", value: when(Some(invite.created_at)) }
                        }
                        div { class: "grid grid-cols-3 gap-3 mb-3",
                            Fact { label: "admin:invites.row.createdByLabel", value: creator }
                            Fact {
                                label: "admin:invites.row.token",
                                value: "…{token}",
                                class: "font-mono text-txt-secondary",
                                title: invite.token.clone(),
                            }
                            Fact { label: "admin:invites.row.lastRedeemed", value: when(invite.last_redeemed_at) }
                        }
                        div { class: "flex items-center gap-2 flex-wrap",
                            if is_active {
                                Act { look: Look::Plain, name: "admin:invites.row.copyLink", onclick: copy }
                                Act {
                                    look: Look::Plain,
                                    name: "common:actions.edit",
                                    onclick: move |()| open.call(Above::Edit),
                                }
                                Act {
                                    look: Look::Danger,
                                    name: "admin:invites.row.revoke",
                                    onclick: move |()| open.call(Above::Revoke),
                                }
                            } else {
                                Act {
                                    look: Look::Good,
                                    name: "admin:invites.row.reinstate",
                                    onclick: move |()| open.call(Above::Reinstate),
                                }
                                Act {
                                    look: Look::Danger,
                                    name: "admin:invites.row.deletePermanently",
                                    onclick: move |()| open.call(Above::Delete),
                                }
                            }
                            button {
                                r#type: "button",
                                class: "text-[11px] text-txt-tertiary hover:text-txt-secondary underline decoration-dotted transition-colors ml-1",
                                onclick: move |_| open.call(Above::Redemptions),
                                {texts.get("admin:invites.row.viewRedemptions")}
                            }
                        }
                    }
                }
            }
            match above() {
                None => rsx! {},
                Some(Above::Edit) => rsx! {
                    InviteForm { purpose: Purpose::Edit(invite.clone()), ondone: onchange, onclose: close }
                },
                Some(Above::Reinstate) => rsx! {
                    InviteForm { purpose: Purpose::Reinstate(invite.clone()), ondone: onchange, onclose: close }
                },
                Some(Above::Redemptions) => rsx! {
                    Redemptions { invite: invite.clone(), onclose: close }
                },
                Some(Above::Revoke) => rsx! {
                    End { invite: invite.clone(), is_deletion: false, ondone: onchange, onclose: close }
                },
                Some(Above::Delete) => rsx! {
                    End { invite: invite.clone(), is_deletion: true, ondone: onchange, onclose: close }
                },
            }
        }
    }
}

#[component]
fn Fact(
    label: &'static str,
    value: String,
    #[props(default = "text-txt-secondary")] class: &'static str,
    /// All of it, where only a part is shown.
    #[props(default)]
    title: Option<String>,
) -> Element {
    let texts = use_texts();
    rsx! {
        div { class: "min-w-0",
            div { class: "text-[10px] text-txt-tertiary uppercase tracking-wider mb-0.5", {texts.get(label)} }
            div {
                class: "text-xs truncate {class}",
                title: title.unwrap_or_else(|| value.clone()),
                {value.clone()}
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
    Plain,
    Good,
    Danger,
}

#[component]
fn Act(look: Look, name: &'static str, onclick: Callback<()>) -> Element {
    let texts = use_texts();
    let color = match look {
        Look::Plain => "bg-accent-lavender/10 text-accent-lavender hover:bg-accent-lavender/20",
        Look::Good => "bg-status-online/10 text-status-online hover:bg-status-online/20",
        Look::Danger => "bg-accent-rose/10 text-txt-danger hover:bg-accent-rose/20",
    };
    rsx! {
        button {
            r#type: "button",
            class: "px-3 py-1.5 text-xs font-medium {color} rounded transition-colors touch:min-h-10",
            onclick: move |_| onclick.call(()),
            {texts.get(name)}
        }
    }
}

async fn end(api: &Api, invite: &InviteSummary, is_deletion: bool) -> Answer<()> {
    if is_deletion {
        api.delete_invite(invite.id).await
    } else {
        api.revoke_invite(invite.id).await.map(|_| ())
    }
}

/// Asks before an invite stops working, or goes away for good.
#[component]
fn End(
    invite: InviteSummary,
    is_deletion: bool,
    ondone: Callback<()>,
    onclose: Callback<()>,
) -> Element {
    let texts = use_texts();
    let toasts = use_toasts();
    let account = use_api();
    let mut is_busy = use_signal(|| false);
    let (dialog, done, failed) = if is_deletion {
        (
            "deleteDialog",
            "admin:invites.row.deleted",
            "admin:invites.row.deleteFailed",
        )
    } else {
        (
            "revokeDialog",
            "admin:invites.row.revoked",
            "admin:invites.row.revokeFailed",
        )
    };
    let key = |part: &str| format!("admin:invites.row.{dialog}.{part}");
    let title = texts.fill(&key("title"), &[("name", &invite.name)]);
    let confirm = move |()| {
        let Some(api) = account.peek().clone() else {
            return;
        };
        let invite = invite.clone();
        is_busy.set(true);
        spawn(async move {
            match end(&api, &invite, is_deletion).await {
                Ok(()) => {
                    toasts.show(Tone::Success, texts.get(done));
                    ondone.call(());
                    onclose.call(());
                }
                Err(failure) => {
                    let message = texts.failure(&failure);
                    toasts.warn(texts.fill(failed, &[("message", &message)]));
                    is_busy.set(false);
                }
            }
        });
    };
    rsx! {
        Confirm {
            title,
            label: texts.get(&key("confirm")),
            is_busy: is_busy(),
            onconfirm: confirm,
            onclose,
            Words { pieces: texts.pieces(&key("description"), &[]) }
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use rstest::rstest;
    use veyvox_domain::ids::{ItemId, UserId};

    use super::*;

    /// One that anybody can use for ever.
    pub(in super::super) fn invite(id: u64) -> InviteSummary {
        InviteSummary {
            id: ItemId::new(id),
            token: "0123456789abcdef".to_owned(),
            name: "Friends".to_owned(),
            status: InviteStatus::Active,
            max_uses: None,
            used_count: 0,
            expires_at: None,
            revoked_at: None,
            created_by: UserId::new(1),
            created_by_username: Some("alice".to_owned()),
            created_at: 0,
            last_redeemed_at: None,
            url: "https://example.com/register?invite=0123456789abcdef".to_owned(),
        }
    }

    #[rstest]
    #[case(8, Some(10), true)]
    #[case(7, Some(10), false)]
    #[case(1, Some(1), true)]
    #[case::for_everybody(100, None, false)]
    fn an_invite_is_nearly_used_up_from_four_of_five(
        #[case] used_count: i64,
        #[case] max_uses: Option<i64>,
        #[case] expected: bool,
    ) {
        let invite = InviteSummary {
            used_count,
            max_uses,
            ..invite(1)
        };

        assert_eq!(is_nearly_used_up(&invite), expected);
    }
}
