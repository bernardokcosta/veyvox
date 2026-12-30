//! The dialog for a new invite, for changing one, and for taking one back into use.

use dioxus::prelude::*;
use jiff::tz::TimeZone;
use veyvox_client::api::{Answer, Api};
use veyvox_domain::ids::ItemId;
use veyvox_protocol::{
    Patch,
    admin::{ChangeInvite, InviteStatus, InviteSummary, NewInvite},
};

use super::{
    super::parts::{Label, Line, length, whole},
    expiry::{Choice, Expiry, Until, until},
};
use crate::{
    account::use_api,
    host::{now_ms, use_host},
    layers::{Dialog, OnPhone},
    parts::{Radio, Tone, use_toasts},
    texts::{Texts, use_texts},
};

const NAME_MAX: usize = 64;

/// What the dialog is for.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Purpose {
    Create,
    Edit(InviteSummary),
    Reinstate(InviteSummary),
}

impl Purpose {
    /// The part of the texts for it.
    const fn words(&self) -> &'static str {
        match self {
            Self::Create => "createModal",
            Self::Edit(_) => "editModal",
            Self::Reinstate(_) => "reinstateModal",
        }
    }

    const fn invite(&self) -> Option<&InviteSummary> {
        match self {
            Self::Create => None,
            Self::Edit(invite) | Self::Reinstate(invite) => Some(invite),
        }
    }

    /// Whether the old link does not work any more.
    fn needs_new_link(&self) -> bool {
        matches!(self, Self::Reinstate(invite) if invite.status == InviteStatus::Revoked)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Draft {
    name: String,
    is_unlimited: bool,
    max_uses: String,
    expiry: Choice,
    /// The time for [`Choice::Custom`].
    typed: String,
}

/// What cannot be sent like that.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refused {
    Name,
    MaxUses,
    /// It was used more often already.
    BelowUsed(i64),
    /// It could still not be used.
    NotAbove(i64),
    Expiry,
    Unchanged,
}

/// What to send.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Request {
    Create(NewInvite),
    Edit(ItemId, ChangeInvite),
    Reinstate(ItemId, ChangeInvite),
}

impl Draft {
    fn new(purpose: &Purpose) -> Self {
        let invite = purpose.invite();
        let max_uses = invite.and_then(|invite| invite.max_uses);
        let is_unlimited = max_uses.is_none();
        let max_uses = match purpose {
            Purpose::Create | Purpose::Edit(_) => max_uses.unwrap_or(1),
            Purpose::Reinstate(invite) => max_uses.unwrap_or_default().max(invite.used_count + 1),
        };
        Self {
            name: invite.map_or_else(String::new, |invite| invite.name.clone()),
            is_unlimited,
            max_uses: max_uses.to_string(),
            expiry: match purpose {
                Purpose::Edit(_) => Choice::Keep,
                Purpose::Create | Purpose::Reinstate(_) => Choice::USUAL,
            },
            typed: String::new(),
        }
    }

    /// Checks what the server would refuse. A changed invite only says what is different.
    fn request(&self, purpose: &Purpose, now_ms: i64, zone: &TimeZone) -> Result<Request, Refused> {
        let name = self.name.trim();
        let max_uses = if self.is_unlimited {
            None
        } else {
            let most = whole(&self.max_uses).filter(|uses| *uses >= 1);
            Some(i64::from(most.ok_or(Refused::MaxUses)?))
        };
        let expires = until(self.expiry, &self.typed, now_ms, zone).ok_or(Refused::Expiry);
        let is_named = (1..=NAME_MAX).contains(&length(name));
        let uses = |most: Option<i64>| most.map_or(Patch::Clear, Patch::Set);
        let end = |until: Until| match until {
            Until::AsItIs => Patch::Keep,
            Until::At(at) => at.map_or(Patch::Clear, Patch::Set),
        };
        match purpose {
            Purpose::Create | Purpose::Edit(_) if !is_named => Err(Refused::Name),
            Purpose::Create => Ok(Request::Create(NewInvite {
                name: name.to_owned(),
                max_uses,
                expires_at: match expires? {
                    Until::AsItIs => None,
                    Until::At(at) => at,
                },
            })),
            Purpose::Edit(invite) => {
                if max_uses.is_some_and(|most| most < invite.used_count) {
                    return Err(Refused::BelowUsed(invite.used_count));
                }
                let change = ChangeInvite {
                    name: (name != invite.name).then(|| name.to_owned()),
                    max_uses: if max_uses == invite.max_uses {
                        Patch::Keep
                    } else {
                        uses(max_uses)
                    },
                    expires_at: end(expires?),
                };
                if change == ChangeInvite::default() {
                    Err(Refused::Unchanged)
                } else {
                    Ok(Request::Edit(invite.id, change))
                }
            }
            Purpose::Reinstate(invite) => {
                if max_uses.is_some_and(|most| most <= invite.used_count) {
                    return Err(Refused::NotAbove(invite.used_count));
                }
                Ok(Request::Reinstate(
                    invite.id,
                    ChangeInvite {
                        name: None,
                        max_uses: uses(max_uses),
                        expires_at: end(expires?),
                    },
                ))
            }
        }
    }
}

fn why(texts: Texts, refused: Refused) -> String {
    match refused {
        Refused::Name => texts.get("admin:invites.form.nameLength"),
        Refused::MaxUses => texts.get("admin:invites.form.maxUsesInteger"),
        Refused::BelowUsed(used) => texts.fill(
            "admin:invites.editModal.maxUsesBelowUsed",
            &[("used", &used)],
        ),
        Refused::NotAbove(used) => texts.fill(
            "admin:invites.reinstateModal.maxUsesMin",
            &[("min", &(used + 1)), ("used", &used)],
        ),
        Refused::Expiry => texts.get("admin:invites.expiry.invalidFuture"),
        Refused::Unchanged => texts.get("admin:invites.editModal.noChanges"),
    }
}

/// What to say afterwards, and the link to copy if it is a new one.
async fn send(api: &Api, request: Request) -> Answer<(&'static str, Option<String>)> {
    Ok(match request {
        Request::Create(new) => {
            let made = api.create_invite(&new).await?;
            ("admin:invites.createModal.createdCopied", Some(made.url))
        }
        Request::Edit(id, change) => {
            api.change_invite(id, &change).await?;
            ("admin:invites.editModal.updated", None)
        }
        Request::Reinstate(id, change) => {
            let answer = api.reinstate_invite(id, &change).await?;
            if answer.token_rotated {
                (
                    "admin:invites.reinstateModal.doneCopied",
                    Some(answer.invite.url),
                )
            } else {
                ("admin:invites.reinstateModal.doneSameLink", None)
            }
        }
    })
}

#[component]
pub(super) fn InviteForm(
    purpose: Purpose,
    /// Something is different now.
    ondone: Callback<()>,
    onclose: Callback<()>,
) -> Element {
    let texts = use_texts();
    let toasts = use_toasts();
    let host = use_host();
    let account = use_api();
    let purpose = use_signal(|| purpose);
    let mut draft = use_signal(|| Draft::new(&purpose.peek()));
    let mut is_busy = use_signal(|| false);
    let words = purpose.read().words();
    let text = move |what: &str| texts.get(&format!("admin:invites.{words}.{what}"));
    let submit = use_callback(move |()| {
        let Some(api) = account.peek().clone().filter(|_| !*is_busy.peek()) else {
            return;
        };
        let request = draft
            .peek()
            .request(&purpose.peek(), now_ms(), &TimeZone::system());
        let request = match request {
            Ok(request) => request,
            Err(refused) => {
                toasts.warn(why(texts, refused));
                return;
            }
        };
        let host = host.clone();
        is_busy.set(true);
        spawn(async move {
            match send(&api, request).await {
                Ok((said, link)) => {
                    if let Some(link) = link {
                        host.copy(link);
                    }
                    toasts.show(Tone::Success, texts.get(said));
                    ondone.call(());
                    onclose.call(());
                }
                Err(failure) => {
                    let key = format!("admin:invites.{words}.failed");
                    let message = texts.failure(&failure);
                    toasts.warn(texts.fill(&key, &[("message", &message)]));
                    is_busy.set(false);
                }
            }
        });
    });
    let close = use_callback(move |()| {
        if !is_busy() {
            onclose.call(());
        }
    });

    let now = draft();
    let known = purpose();
    let is_new = known == Purpose::Create;
    let title = match known.invite() {
        Some(invite) => texts.fill(
            &format!("admin:invites.{words}.title"),
            &[("name", &invite.name)],
        ),
        None => text("title"),
    };
    let hint = match &known {
        Purpose::Reinstate(_) if known.needs_new_link() => "descriptionRevoked",
        Purpose::Reinstate(_) => "descriptionLapsed",
        Purpose::Create | Purpose::Edit(_) => "description",
    };
    let used = match &known {
        Purpose::Create => None,
        Purpose::Edit(invite) => Some(texts.fill(
            "admin:invites.editModal.used",
            &[("used", &invite.used_count)],
        )),
        Purpose::Reinstate(invite) => {
            let most = invite
                .max_uses
                .map_or_else(|| "∞".to_owned(), |most| most.to_string());
            Some(texts.fill(
                "admin:invites.reinstateModal.maxUsesMeta",
                &[("max", &most), ("used", &invite.used_count)],
            ))
        }
    };
    let action = if is_busy() {
        "submitting"
    } else if known.needs_new_link() {
        "submitNewLink"
    } else {
        "submit"
    };
    rsx! {
        Dialog { title, on_phone: OnPhone::Full, onclose: close,
            Hint { text: text(hint) }
            div { class: "space-y-5",
                if known.needs_new_link() {
                    div { class: "p-3 rounded-lg bg-accent-amber/10 border border-accent-amber/20 text-[13px] text-accent-amber",
                        {text("newLinkWarning")}
                    }
                }
                if !matches!(known, Purpose::Reinstate(_)) {
                    div {
                        Label { text: texts.get("admin:invites.form.name") }
                        Line {
                            value: now.name,
                            name: texts.get("admin:invites.form.name"),
                            placeholder: if is_new { texts.get("admin:invites.form.namePlaceholder") } else { String::new() },
                            most: NAME_MAX,
                            is_first: true,
                            is_off_limits: is_busy(),
                            onchange: move |name| draft.write().name = name,
                            onenter: submit,
                        }
                    }
                }
                div {
                    div { class: "text-[11px] font-semibold text-txt-tertiary uppercase tracking-wider mb-2",
                        {texts.get("admin:invites.form.maxUses")}
                        if let Some(used) = used {
                            span { class: "normal-case font-normal text-txt-tertiary", " {used}" }
                        }
                    }
                    MaxUses {
                        is_unlimited: now.is_unlimited,
                        max_uses: now.max_uses,
                        is_off_limits: is_busy(),
                        onlimit: move |is_limited: bool| draft.write().is_unlimited = !is_limited,
                        ontype: move |max_uses| {
                            let mut draft = draft.write();
                            draft.max_uses = max_uses;
                            draft.is_unlimited = false;
                        },
                        onenter: submit,
                    }
                }
                div {
                    div { class: "text-[11px] font-semibold text-txt-tertiary uppercase tracking-wider mb-2",
                        {texts.get("admin:invites.form.expires")}
                    }
                    Expiry {
                        choice: now.expiry,
                        typed: now.typed,
                        can_keep: matches!(known, Purpose::Edit(_)),
                        is_off_limits: is_busy(),
                        onchoose: move |choice| draft.write().expiry = choice,
                        ontype: move |typed| draft.write().typed = typed,
                    }
                }
                div { class: "flex justify-center pt-2",
                    div { class: "glass-bubble rounded-full px-4 py-2 flex items-center gap-3 animate-slide-up",
                        button {
                            r#type: "button",
                            class: "px-3 py-1 text-sm text-txt-secondary hover:text-txt-primary transition-colors disabled:opacity-50 touch:min-h-10",
                            disabled: is_busy(),
                            onclick: move |_| close.call(()),
                            {texts.get("common:actions.cancel")}
                        }
                        button {
                            r#type: "button",
                            class: "px-4 py-1.5 bg-accent-primary hover:bg-accent-primary/80 text-white text-sm font-medium rounded-full transition-colors disabled:opacity-50 touch:min-h-10",
                            disabled: is_busy(),
                            onclick: move |_| submit.call(()),
                            {text(action)}
                        }
                    }
                }
            }
        }
    }
}

/// What the dialog is about, next to a link.
#[component]
fn Hint(text: String) -> Element {
    rsx! {
        div { class: "flex items-start gap-3 -mt-1 mb-4",
            div { class: "w-10 h-10 rounded-lg bg-accent-lavender/15 flex items-center justify-center flex-shrink-0",
                svg {
                    class: "text-accent-lavender",
                    width: "20",
                    height: "20",
                    view_box: "0 0 24 24",
                    fill: "none",
                    stroke: "currentColor",
                    stroke_width: "2",
                    stroke_linecap: "round",
                    stroke_linejoin: "round",
                    path { d: "M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71" }
                    path { d: "M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71" }
                }
            }
            p { class: "text-[13px] text-txt-secondary leading-snug min-w-0", {text} }
        }
    }
}

#[component]
fn MaxUses(
    is_unlimited: bool,
    max_uses: String,
    is_off_limits: bool,
    onlimit: Callback<bool>,
    ontype: Callback<String>,
    onenter: Callback<()>,
) -> Element {
    const ROW: &str = "flex items-center gap-2 text-sm cursor-pointer";
    let texts = use_texts();
    let limit = move |is_limited| {
        if !is_off_limits {
            onlimit.call(is_limited);
        }
    };
    rsx! {
        div { role: "radiogroup", class: "flex items-center gap-4 flex-wrap",
            div { class: ROW, onclick: move |_| limit(false),
                Radio { is_on: is_unlimited }
                span { class: "text-txt-primary", {texts.get("admin:invites.form.unlimited")} }
            }
            div { class: ROW, onclick: move |_| limit(true),
                Radio { is_on: !is_unlimited }
                Line {
                    value: max_uses,
                    name: texts.get("admin:invites.form.maxUses"),
                    is_off_limits,
                    class: "input-standard w-16 text-center disabled:opacity-50",
                    onchange: ontype,
                    onenter,
                }
                span { class: "text-txt-secondary", {texts.get("admin:invites.form.uses")} }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::{super::row::tests::invite, *};

    const NOW: i64 = 1_800_000_000_000;

    fn asked(purpose: &Purpose, change: impl FnOnce(&mut Draft)) -> Result<Request, Refused> {
        let mut draft = Draft::new(purpose);
        change(&mut draft);
        draft.request(purpose, NOW, &TimeZone::UTC)
    }

    fn used(times: i64, of: Option<i64>) -> InviteSummary {
        InviteSummary {
            used_count: times,
            max_uses: of,
            ..invite(5)
        }
    }

    #[test]
    fn a_new_invite_works_for_a_week_and_for_everybody() {
        let request = asked(&Purpose::Create, |draft| {
            draft.name = " Friends ".to_owned();
        });

        assert_eq!(
            request,
            Ok(Request::Create(NewInvite {
                name: "Friends".to_owned(),
                max_uses: None,
                expires_at: Some(NOW + 7 * 24 * 60 * 60 * 1000),
            }))
        );
    }

    #[rstest]
    #[case::nameless("  ", "1", Refused::Name)]
    #[case::nobody("Friends", "0", Refused::MaxUses)]
    #[case::half("Friends", "1.5", Refused::MaxUses)]
    fn what_the_server_refuses_is_not_sent(
        #[case] name: &str,
        #[case] max_uses: &str,
        #[case] expected: Refused,
    ) {
        let request = asked(&Purpose::Create, |draft| {
            draft.name = name.to_owned();
            draft.max_uses = max_uses.to_owned();
            draft.is_unlimited = false;
        });

        assert_eq!(request, Err(expected));
    }

    #[test]
    fn only_what_is_different_is_changed() {
        let purpose = Purpose::Edit(used(2, Some(5)));

        assert_eq!(asked(&purpose, |_| ()), Err(Refused::Unchanged));
        assert_eq!(
            asked(&purpose, |draft| draft.is_unlimited = true),
            Ok(Request::Edit(
                ItemId::new(5),
                ChangeInvite {
                    max_uses: Patch::Clear,
                    ..ChangeInvite::default()
                }
            ))
        );
    }

    #[test]
    fn an_invite_cannot_have_been_used_too_often() {
        let edit = Purpose::Edit(used(3, Some(5)));
        let reinstate = Purpose::Reinstate(used(3, Some(3)));
        let limit = |most: &str| {
            let most = most.to_owned();
            move |draft: &mut Draft| draft.max_uses = most
        };

        assert_eq!(asked(&edit, limit("2")), Err(Refused::BelowUsed(3)));
        assert!(asked(&edit, limit("3")).is_ok());
        assert_eq!(asked(&reinstate, limit("3")), Err(Refused::NotAbove(3)));
        assert_eq!(Draft::new(&reinstate).max_uses, "4");
        assert!(asked(&reinstate, |_| ()).is_ok());
    }
}
