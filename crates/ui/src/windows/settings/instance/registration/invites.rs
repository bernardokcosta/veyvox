use dioxus::prelude::*;
use veyvox_domain::ids::ItemId;
use veyvox_protocol::admin::InviteSummary;

use super::{
    super::parts::{ActButton, Look},
    filter::{Filter, FilterButton},
    form::{InviteForm, Purpose},
    row::Row,
};
use crate::{account::use_api, parts::use_toasts, texts::use_texts};

/// All invites.
#[derive(Debug, Clone, PartialEq)]
struct Lists {
    active: Vec<InviteSummary>,
    /// Those that cannot be used any more.
    over: Vec<InviteSummary>,
}

/// The links that let somebody sign up while nobody else can.
#[component]
pub(super) fn Invites() -> Element {
    let texts = use_texts();
    let toasts = use_toasts();
    let account = use_api();
    let mut lists = use_signal(|| None::<Lists>);
    let mut has_failed = use_signal(|| false);
    let mut is_archive = use_signal(|| false);
    let mut open = use_signal(|| None::<ItemId>);
    let mut is_creating = use_signal(|| false);
    // Each list keeps its own.
    let mut filters = use_signal(|| [Filter::default(), Filter::default()]);
    let load = move || async move {
        let Some(api) = account.peek().clone() else {
            return;
        };
        let (active, over) = tokio::join!(api.invites(false), api.invites(true));
        if let (Ok(active), Ok(over)) = (active, over) {
            has_failed.set(false);
            lists.set(Some(Lists { active, over }));
        } else {
            has_failed.set(true);
            toasts.warn(texts.get("admin:invites.loadFailed"));
        }
    };
    use_future(load);
    let reload = use_callback(move |()| {
        spawn(load());
    });

    let known = lists();
    let count = |is_archive: bool| {
        let count = |lists: &Lists| {
            if is_archive {
                lists.over.len()
            } else {
                lists.active.len()
            }
        };
        known.as_ref().map_or(0, count)
    };
    let which = usize::from(is_archive());
    let filter = filters.read()[which].clone();
    let shown = known.as_ref().map(|lists| {
        filter.apply(if is_archive() {
            &lists.over
        } else {
            &lists.active
        })
    });
    let nothing = match &shown {
        None if has_failed() => Some("admin:invites.loadFailed"),
        None => Some("common:states.loading"),
        Some(_) if count(is_archive()) > 0 => None,
        Some(_) if is_archive() => Some("admin:invites.emptyArchived"),
        Some(_) => Some("admin:invites.emptyActive"),
    };
    let tabs = [
        (false, "admin:invites.tabs.active"),
        (true, "admin:invites.tabs.archived"),
    ];
    let is_empty = shown.as_ref().is_some_and(Vec::is_empty);
    rsx! {
        div { class: "border-t border-tint/[0.06] pt-5",
            div { class: "flex items-center justify-between mb-3",
                div { class: "text-[11px] font-semibold text-txt-tertiary uppercase tracking-wider",
                    {texts.get("admin:invites.label")}
                }
                ActButton {
                    look: Look::Main,
                    text: texts.get("admin:invites.create"),
                    onclick: move |()| is_creating.set(true),
                }
            }
            div { class: "flex items-center justify-between mb-3",
                div { role: "tablist", class: "flex bg-tint/[0.04] rounded-md p-0.5",
                    for (is_other , name) in tabs {
                        button {
                            key: "{name}",
                            r#type: "button",
                            role: "tab",
                            "aria-selected": "{is_archive() == is_other}",
                            class: "inline-flex items-baseline px-3 py-1 text-xs font-medium rounded transition-colors touch:min-h-10",
                            class: if is_archive() == is_other { "bg-tint/[0.08] text-txt-primary" } else { "text-txt-tertiary hover:text-txt-secondary" },
                            onclick: move |_| {
                                is_archive.set(is_other);
                                open.set(None);
                            },
                            {texts.get(name)}
                            span { class: "text-[10px] text-txt-tertiary ml-1.5", "{count(is_other)}" }
                        }
                    }
                }
                FilterButton {
                    filter,
                    is_archive: is_archive(),
                    onchange: move |filter| filters.write()[which] = filter,
                }
            }
            if let Some(nothing) = nothing {
                div { class: "text-sm text-txt-tertiary", {texts.get(nothing)} }
            } else if is_empty {
                div { class: "text-[11px] text-txt-tertiary py-3 text-center",
                    {texts.get("admin:invites.noMatch")}
                }
            }
            div { class: "space-y-2",
                for invite in shown.unwrap_or_default() {
                    Row {
                        key: "{invite.id}",
                        is_open: open() == Some(invite.id),
                        ontoggle: {
                            let id = invite.id;
                            move |()| {
                                let next = (open() != Some(id)).then_some(id);
                                open.set(next);
                            }
                        },
                        onchange: reload,
                        invite,
                    }
                }
            }
            if is_creating() {
                InviteForm {
                    purpose: Purpose::Create,
                    ondone: reload,
                    onclose: move |()| is_creating.set(false),
                }
            }
        }
    }
}
