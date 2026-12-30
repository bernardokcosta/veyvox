use std::time::Duration;

use dioxus::prelude::*;
use jiff::civil::Date;
use veyvox_client::api::{Answer, Failure};
use veyvox_client::time::sleep;
use veyvox_domain::ids::UserId;
use veyvox_locale::DateStyle;
use veyvox_protocol::admin::{AccountPage, AccountQuery, AdminUser};

use super::parts::{Heading, Line, Words, Wrong};
use crate::{
    account::{use_api, use_view},
    host::use_host,
    layers::{Confirm, Danger},
    parts::{Avatar, BotBadge, Check, Select},
    texts::use_texts,
};

const PAGE_SIZE: u32 = 50;
/// How long somebody stops typing before the server is asked.
const PAUSE: Duration = Duration::from_millis(300);

const SHIELD: &str = "M9 12.75L11.25 15 15 9.75m-3-7.036A11.959 11.959 0 013.598 6 11.99 11.99 0 003 9.749c0 5.592 3.824 10.29 9 11.623 5.176-1.332 9-6.03 9-11.622 0-1.31-.21-2.571-.598-3.751h-.152c-3.196 0-6.1-1.248-8.25-3.285z";
const KEY: &str = "M15.75 5.25a3 3 0 013 3m3 0a6 6 0 01-7.029 5.912c-.563-.097-1.159.026-1.563.43L10.5 17.25H8.25v2.25H6v2.25H2.25v-2.818c0-.597.237-1.17.659-1.591l6.499-6.499c.404-.404.527-1 .43-1.563A6 6 0 1121.75 8.25z";
const BIN: &str = "M14.74 9l-.346 9m-4.788 0L9.26 9m9.968-3.21c.342.052.682.107 1.022.166m-1.022-.165L18.16 19.673a2.25 2.25 0 01-2.244 2.077H8.084a2.25 2.25 0 01-2.244-2.077L4.772 5.79m14.456 0a48.108 48.108 0 00-3.478-.397m-12 .562c.34-.059.68-.114 1.022-.165m0 0a48.11 48.11 0 013.478-.397m7.5 0v-.916c0-1.18-.91-2.164-2.09-2.201a51.964 51.964 0 00-3.32 0c-1.18.037-2.09 1.022-2.09 2.201v.916m7.5 0a48.667 48.667 0 00-7.5 0";

/// Which accounts to show. Roles and orders are in the words of the server; "" is all, and
/// the newest first.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Filter {
    words: String,
    page: u32,
    shows_deleted: bool,
    role: &'static str,
    joined_after: String,
    joined_before: String,
    order: &'static str,
}

impl Default for Filter {
    fn default() -> Self {
        Self {
            words: String::new(),
            page: 1,
            shows_deleted: false,
            role: "",
            joined_after: String::new(),
            joined_before: String::new(),
            order: "",
        }
    }
}

impl Filter {
    fn query(&self) -> AccountQuery {
        let said = |text: &str| Some(text.to_owned()).filter(|text| !text.is_empty());
        // The server would list everybody for half a date.
        let day = |text: &str| said(text.trim()).filter(|text| is_day(text));
        AccountQuery {
            q: said(&self.words),
            page: Some(self.page.to_string()),
            page_size: Some(PAGE_SIZE.to_string()),
            show_deleted: self.shows_deleted.then(|| "true".to_owned()),
            role: said(self.role),
            joined_after: day(&self.joined_after),
            joined_before: day(&self.joined_before),
            sort: said(self.order),
        }
    }

    /// Whether it leaves something out, or changes the order.
    fn is_set(&self) -> bool {
        Self {
            page: 1,
            ..self.clone()
        } != Self::default()
    }
}

/// `2026-03-15`
fn is_day(text: &str) -> bool {
    text.parse::<Date>().is_ok()
}

fn pages(total: i64) -> u32 {
    let total = u32::try_from(total).unwrap_or_default();
    total.div_ceil(PAGE_SIZE).max(1)
}

/// What is asked once more before it is done.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Plan {
    Demote(AdminUser),
    Reset(AdminUser),
    Delete(AdminUser),
}

#[component]
pub(super) fn Users() -> Element {
    let texts = use_texts();
    let account = use_api();
    let me = use_view(|world| world.me().id);
    let mut filter = use_signal(Filter::default);
    let mut shown = use_signal(|| None::<AccountPage>);
    let mut failure = use_signal(|| None::<Failure>);
    let mut plan = use_signal(|| None::<Plan>);
    let mut is_busy = use_signal(|| false);
    let mut password = use_signal(|| None::<(UserId, String)>);
    // Answers to earlier questions come too late.
    let mut turn = use_signal(|| 0_u32);

    let load = use_callback(move |pause: Duration| {
        turn += 1;
        let own = *turn.peek();
        spawn(async move {
            if !pause.is_zero() {
                sleep(pause).await;
            }
            let api = account.peek().clone();
            let Some(api) = api.filter(|_| *turn.peek() == own) else {
                return;
            };
            failure.set(None);
            let query = filter.peek().query();
            let answer = api.accounts(&query).await;
            if *turn.peek() != own {
                return;
            }
            match answer {
                Ok(page) => shown.set(Some(page)),
                Err(why) => failure.set(Some(why)),
            }
        });
    });
    use_hook(move || load.call(Duration::ZERO));
    // Another filter begins with its first page.
    let choose = use_callback(move |next: Filter| {
        filter.set(Filter { page: 1, ..next });
        load.call(Duration::ZERO);
    });
    let turn_page = move |page| {
        filter.write().page = page;
        load.call(Duration::ZERO);
    };

    let done = use_callback(move |answer: Answer<()>| {
        is_busy.set(false);
        plan.set(None);
        match answer {
            Ok(()) => load.call(Duration::ZERO),
            Err(why) => failure.set(Some(why)),
        }
    });
    let promote = use_callback(move |id: UserId| {
        let Some(api) = account.peek().clone() else {
            return;
        };
        spawn(async move { done.call(api.set_admin(id, true).await.map(|_| ())) });
    });
    let carry_out = use_callback(move |()| {
        let (Some(api), Some(next)) = (account.peek().clone(), plan.peek().clone()) else {
            return;
        };
        is_busy.set(true);
        failure.set(None);
        spawn(async move {
            done.call(match next {
                Plan::Demote(user) => api.set_admin(user.id, false).await.map(|_| ()),
                Plan::Delete(user) => api.delete_account_of(user.id).await,
                Plan::Reset(user) => {
                    password.set(None);
                    let answer = api.reset_password(user.id).await;
                    answer.map(|new| password.set(Some((user.id, new))))
                }
            });
        });
    });

    let current = filter();
    let failed = failure().map(|failure| texts.failure(&failure));
    rsx! {
        div { class: "space-y-4",
            Heading {
                title: texts.get("admin:users.title"),
                hint: texts.get("admin:users.description"),
            }
            div { class: "flex items-center gap-3",
                Line {
                    value: current.words.clone(),
                    name: texts.get("admin:users.searchPlaceholder"),
                    placeholder: texts.get("admin:users.searchPlaceholder"),
                    class: "input-search flex-1",
                    onchange: move |words| {
                        let next = Filter { words, page: 1, ..filter.peek().clone() };
                        filter.set(next);
                        load.call(PAUSE);
                    },
                }
            }
            Filters { filter: current.clone(), onchange: choose }
            if let Some(text) = failed.clone() {
                Wrong { text }
            }
            match shown() {
                None if failed.is_none() => rsx! {
                    div { class: "text-sm text-txt-tertiary py-4", {texts.get("admin:users.loading")} }
                },
                None => rsx! {},
                Some(page) => rsx! {
                    div { class: "space-y-1.5",
                        if page.users.is_empty() {
                            div { class: "text-sm text-txt-tertiary py-4 text-center", {texts.get("admin:users.empty")} }
                        }
                        for user in page.users {
                            Row {
                                key: "{user.id}",
                                is_self: me == Some(user.id),
                                password: password().filter(|(id, _)| *id == user.id).map(|(_, password)| password),
                                user,
                                onplan: move |next| plan.set(Some(next)),
                                onpromote: promote,
                                onseen: move |()| password.set(None),
                            }
                        }
                    }
                    Pages { page: current.page, total: page.total, onturn: turn_page }
                },
            }
            if let Some(plan_now) = plan() {
                Ask {
                    plan: plan_now,
                    is_busy: is_busy(),
                    onconfirm: carry_out,
                    onclose: move |()| plan.set(None),
                }
            }
        }
    }
}

#[component]
fn Filters(filter: Filter, onchange: Callback<Filter>) -> Element {
    const FIELD: &str = "input-search text-xs py-1 h-7";
    let texts = use_texts();
    let filter = use_memo(use_reactive!(|filter| filter));
    let choices = |keys: &[(&'static str, &str)]| -> Vec<(&'static str, String)> {
        keys.iter()
            .map(|(value, key)| (*value, texts.get(key)))
            .collect()
    };
    let roles = choices(&[
        ("", "admin:users.filters.allRoles"),
        ("admin", "admin:users.filters.admin"),
        ("non-admin", "admin:users.filters.nonAdmin"),
        ("bot", "admin:users.filters.bot"),
    ]);
    let orders = choices(&[
        ("", "admin:users.filters.newest"),
        ("oldest", "admin:users.filters.oldest"),
        ("az", "common:labels.nameAZ"),
        ("za", "admin:users.filters.nameDesc"),
    ]);
    let current = filter();
    let deleted = texts.get("admin:users.filters.deleted");
    rsx! {
        div { class: "flex items-center gap-2 flex-wrap",
            Select {
                value: current.role,
                choices: roles,
                name: texts.get("admin:users.filters.allRoles"),
                class: FIELD,
                onchange: move |role| onchange.call(Filter { role, ..filter() }),
            }
            Day {
                name: texts.get("admin:users.filters.joinedAfter"),
                value: current.joined_after.clone(),
                onchange: move |joined_after| onchange.call(Filter { joined_after, ..filter() }),
            }
            Day {
                name: texts.get("admin:users.filters.joinedBefore"),
                value: current.joined_before.clone(),
                onchange: move |joined_before| onchange.call(Filter { joined_before, ..filter() }),
            }
            Select {
                value: current.order,
                choices: orders,
                name: texts.get("admin:users.filters.newest"),
                class: FIELD,
                onchange: move |order| onchange.call(Filter { order, ..filter() }),
            }
            div {
                class: "flex items-center gap-1.5 text-xs text-txt-secondary cursor-pointer whitespace-nowrap",
                onclick: move |_| {
                    onchange.call(Filter { shows_deleted: !filter().shows_deleted, ..filter() });
                },
                Check {
                    is_on: current.shows_deleted,
                    name: deleted.clone(),
                    size: 12,
                    onchange: move |shows_deleted| onchange.call(Filter { shows_deleted, ..filter() }),
                }
                {deleted}
            }
            if current.is_set() {
                button {
                    r#type: "button",
                    class: "text-xs text-accent-primary hover:text-accent-primary/80 whitespace-nowrap",
                    onclick: move |_| onchange.call(Filter::default()),
                    {texts.get("admin:users.filters.clear")}
                }
            }
        }
    }
}

/// A day, typed: the renderer has no calendar. The placeholder says what it is for.
#[component]
fn Day(name: String, value: String, onchange: Callback<String>) -> Element {
    let is_wrong = !value.trim().is_empty() && !is_day(value.trim());
    let title = format!("{name} (YYYY-MM-DD)");
    rsx! {
        span { class: "flex", title,
            Line {
                value,
                name: name.clone(),
                placeholder: name,
                is_wrong,
                class: if is_wrong { "input-search text-xs px-2 py-1 h-7 w-[136px] text-txt-danger" } else { "input-search text-xs px-2 py-1 h-7 w-[136px]" },
                onchange,
            }
        }
    }
}

#[component]
fn Row(
    user: AdminUser,
    is_self: bool,
    /// The one they got a moment ago.
    #[props(!optional)]
    password: Option<String>,
    onplan: Callback<Plan>,
    onpromote: Callback<UserId>,
    onseen: Callback<()>,
) -> Element {
    let texts = use_texts();
    let id = user.id;
    let is_deleted = user.is_deleted;
    let faded = if is_deleted { "opacity-50" } else { "" };
    let shown_name = user.display_name.clone().filter(|name| !name.is_empty());
    let has_password = password.is_some();
    let to_demote = user.clone();
    let to_reset = user.clone();
    let to_delete = user.clone();
    rsx! {
        div {
            div {
                class: "flex items-center gap-3 rounded-lg bg-tint/[0.02] p-3.5",
                class: if has_password { "rounded-b-none" },
                div { class: faded,
                    Avatar {
                        picture: user.avatar.clone(),
                        name: shown_name.clone().unwrap_or_else(|| user.username.clone()),
                        id: user.id.to_string(),
                        color: user.avatar_color.clone(),
                        size: 32,
                    }
                }
                div { class: "flex-1 min-w-0 {faded}",
                    div { class: "flex items-center gap-2",
                        span {
                            class: "text-sm font-medium text-txt-primary truncate",
                            class: if is_deleted { "line-through" },
                            {user.username.clone()}
                        }
                        if let Some(name) = shown_name.filter(|_| !is_deleted) {
                            span { class: "text-xs text-txt-tertiary truncate", {name} }
                        }
                    }
                    div { class: "flex items-center gap-1.5 mt-0.5",
                        if user.is_admin {
                            span { class: "px-1.5 py-0.5 text-[10px] font-medium rounded bg-accent-amber/20 text-accent-amber",
                                {texts.get("admin:users.badge.admin")}
                            }
                        }
                        if user.is_bot {
                            BotBadge {}
                        }
                        if is_deleted {
                            span { class: "px-1.5 py-0.5 text-[10px] font-medium rounded bg-accent-rose/20 text-accent-rose",
                                {texts.get("admin:users.badge.deleted")}
                            }
                        }
                        span { class: "text-[10px] text-txt-tertiary",
                            {texts.date(user.created_at, DateStyle::Medium)}
                        }
                    }
                }
                if !is_deleted {
                    div { class: "flex items-center gap-1 shrink-0",
                        Act {
                            shape: SHIELD,
                            name: texts.get(if user.is_admin { "admin:users.actions.demote" } else { "admin:users.actions.promote" }),
                            class: if user.is_admin { "text-accent-amber hover:bg-accent-amber/10" } else { "text-txt-tertiary hover:text-txt-secondary hover:bg-tint/[0.06]" },
                            onclick: move |()| {
                                if to_demote.is_admin {
                                    onplan.call(Plan::Demote(to_demote.clone()));
                                } else {
                                    onpromote.call(id);
                                }
                            },
                        }
                        Act {
                            shape: KEY,
                            name: texts.get("admin:users.actions.resetPassword"),
                            class: "text-txt-tertiary hover:text-txt-secondary hover:bg-tint/[0.06]",
                            onclick: move |()| onplan.call(Plan::Reset(to_reset.clone())),
                        }
                        Act {
                            shape: BIN,
                            name: texts.get(if is_self { "admin:users.actions.selfDelete" } else { "admin:users.actions.delete" }),
                            is_off_limits: is_self,
                            class: if is_self { "text-txt-tertiary/30 cursor-not-allowed" } else { "text-txt-tertiary hover:text-accent-rose hover:bg-accent-rose/10" },
                            onclick: move |()| onplan.call(Plan::Delete(to_delete.clone())),
                        }
                    }
                }
            }
            if let Some(password) = password {
                Password { password, onseen }
            }
        }
    }
}

#[component]
fn Act(
    shape: &'static str,
    name: String,
    class: String,
    #[props(default)] is_off_limits: bool,
    onclick: Callback<()>,
) -> Element {
    rsx! {
        button {
            r#type: "button",
            class: "p-1.5 rounded transition-colors {class} touch:p-2.5",
            title: name.clone(),
            "aria-label": name,
            disabled: is_off_limits,
            onclick: move |_| onclick.call(()),
            svg {
                class: "w-4 h-4",
                width: "16",
                height: "16",
                view_box: "0 0 24 24",
                fill: "none",
                stroke: "currentColor",
                stroke_width: "1.5",
                path {
                    stroke_linecap: "round",
                    stroke_linejoin: "round",
                    d: shape,
                }
            }
        }
    }
}

/// The password somebody got. It is shown this once.
#[component]
fn Password(password: String, onseen: Callback<()>) -> Element {
    let texts = use_texts();
    let host = use_host();
    let to_copy = password.clone();
    rsx! {
        div { class: "p-3 bg-status-online/10 border border-status-online/30 border-t-0 rounded-b-lg",
            div { class: "flex items-center justify-between gap-2",
                div { class: "text-xs text-txt-secondary", {texts.get("admin:users.tempPassword.label")} }
                button {
                    r#type: "button",
                    class: "text-txt-tertiary hover:text-txt-secondary text-xs",
                    onclick: move |_| onseen.call(()),
                    {texts.get("common:actions.dismiss")}
                }
            }
            div { class: "mt-1.5 flex items-center gap-2",
                code { class: "px-2 py-1 bg-well/30 rounded text-sm font-mono text-status-online select-all",
                    {password}
                }
                button {
                    r#type: "button",
                    class: "px-2 py-1 bg-tint/[0.06] hover:bg-tint/[0.1] text-txt-secondary text-xs rounded transition-colors touch:min-h-10",
                    onclick: move |_| host.copy(to_copy.clone()),
                    {texts.get("common:actions.copy")}
                }
            }
            div { class: "text-[10px] text-txt-tertiary mt-1", {texts.get("admin:users.tempPassword.note")} }
        }
    }
}

#[component]
fn Pages(page: u32, total: i64, onturn: Callback<u32>) -> Element {
    const BUTTON: &str = "px-3 py-1 text-sm text-txt-secondary hover:text-txt-primary bg-tint/[0.04] hover:bg-tint/[0.08] rounded transition-colors disabled:opacity-30 disabled:cursor-not-allowed touch:min-h-10";
    let texts = use_texts();
    let last = pages(total);
    if last <= 1 {
        return rsx! {};
    }
    let users = texts.count(
        "admin:users.count",
        u64::try_from(total).unwrap_or_default(),
    );
    rsx! {
        div { class: "flex items-center justify-between pt-2",
            button {
                r#type: "button",
                class: BUTTON,
                disabled: page <= 1,
                onclick: move |_| onturn.call(page - 1),
                {texts.get("common:actions.previous")}
            }
            span { class: "text-xs text-txt-tertiary",
                {
                    texts.fill(
                        "admin:users.pagination",
                        &[("page", &page), ("total", &last), ("users", &users)],
                    )
                }
            }
            button {
                r#type: "button",
                class: BUTTON,
                disabled: page >= last,
                onclick: move |_| onturn.call(page + 1),
                {texts.get("common:actions.next")}
            }
        }
    }
}

#[component]
fn Ask(plan: Plan, is_busy: bool, onconfirm: Callback<()>, onclose: Callback<()>) -> Element {
    let texts = use_texts();
    let (dialog, danger, user) = match plan {
        Plan::Demote(user) => ("demoteDialog", Danger::Some, user),
        Plan::Reset(user) => ("resetDialog", Danger::Some, user),
        Plan::Delete(user) => ("deleteDialog", Danger::High, user),
    };
    let key = |part: &str| format!("admin:users.{dialog}.{part}");
    rsx! {
        Confirm {
            title: texts.get(&key("title")),
            label: texts.get(&key("confirm")),
            danger,
            is_busy,
            onconfirm,
            onclose,
            Words { pieces: texts.pieces(&key("description"), &[("username", &user.username)]) }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[test]
    fn nothing_chosen_asks_for_the_first_page_of_all() {
        let query = Filter::default().query();

        assert_eq!(
            query,
            AccountQuery {
                page: Some("1".to_owned()),
                page_size: Some("50".to_owned()),
                ..AccountQuery::default()
            }
        );
        assert!(!Filter::default().is_set());
    }

    #[test]
    fn half_a_date_does_not_reach_the_server() {
        let filter = Filter {
            joined_after: "2026-1".to_owned(),
            joined_before: " 2026-03-15 ".to_owned(),
            ..Filter::default()
        };

        assert_eq!(filter.query().joined_after, None);
        assert_eq!(filter.query().joined_before.as_deref(), Some("2026-03-15"));
        assert!(filter.is_set());
    }

    #[test]
    fn another_page_is_no_filter() {
        let filter = Filter {
            page: 3,
            ..Filter::default()
        };

        assert!(!filter.is_set());
        assert_eq!(filter.query().page.as_deref(), Some("3"));
    }

    #[rstest]
    #[case(0, 1)]
    #[case(50, 1)]
    #[case(51, 2)]
    fn pages_hold_fifty(#[case] total: i64, #[case] expected: u32) {
        assert_eq!(pages(total), expected);
    }
}
