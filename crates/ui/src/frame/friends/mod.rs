//! The page of the friends: who they are, who wants to be one, and finding more.

mod add;
mod found;
mod list;
mod parts;
mod requests;

use dioxus::prelude::*;

use self::{add::Add, list::Friends, requests::Requests};
use crate::{
    account::use_view,
    layout::use_layout,
    parts::{Icon, shortened},
    pocket::Header,
    texts::use_texts,
};

const ADD: &str = "M15 12c2.21 0 4-1.79 4-4s-1.79-4-4-4-4 1.79-4 4 1.79 4 4 4zm-9-2V7H4v3H1v2h3v3h2v-3h3v-2H6zm9 4c-2.67 0-8 1.34-8 4v2h16v-2c0-2.66-5.33-4-8-4z";
const PERSON: &str = "M12 12c2.21 0 4-1.79 4-4s-1.79-4-4-4-4 1.79-4 4 1.79 4 4 4zm0 2c-2.67 0-8 1.34-8 4v2h16v-2c0-2.66-5.33-4-8-4z";
const MESSAGE: &str = "M20 2H4c-1.1 0-1.99.9-1.99 2L2 22l4-4h14c1.1 0 2-.9 2-2V4c0-1.1-.9-2-2-2zM6 9h12v2H6V9zm8 5H6v-2h8v2zm4-5H6V7h12v2z";
const CROSS: &str = "M19 6.41L17.59 5 12 10.59 6.41 5 5 6.41 10.59 12 5 17.59 6.41 19 12 13.41 17.59 19 19 17.59 13.41 12z";
const TICK: &str = "M9 16.17L4.83 12l-1.42 1.41L9 19 21 7l-1.41-1.41z";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Online,
    All,
    Pending,
    Add,
}

const TABS: [(Tab, &str); 3] = [
    (Tab::Online, "common:states.online"),
    (Tab::All, "social:tabs.all"),
    (Tab::Pending, "social:tabs.pending"),
];

#[component]
pub(crate) fn FriendsPage() -> Element {
    let texts = use_texts();
    let layout = use_layout();
    let mut tab = use_signal(|| Tab::Online);
    let is_pocket = layout.is_pocket();
    rsx! {
        div { class: "friends-page flex-1 flex flex-col bg-surface-chat h-full min-w-0",
            if is_pocket {
                Header { title: texts.get("common:labels.friends"),
                    AddButton { tab }
                }
                div { class: "flex gap-1 px-3 pt-3 flex-shrink-0", Tabs { tab } }
            }
            div { class: "flex-1 overflow-y-auto",
                div {
                    class: "w-full max-w-[880px] mx-auto space-y-4",
                    class: if is_pocket { "p-3" } else { "px-6 py-5" },
                    if !is_pocket {
                        div { class: "flex items-center gap-4",
                            if !layout.is_compact() {
                                h1 { class: "text-xl font-semibold text-txt-primary flex-shrink-0",
                                    {texts.get("common:labels.friends")}
                                }
                            }
                            div { class: "flex flex-1 items-center gap-1 min-w-0 overflow-x-auto no-scrollbar",
                                Tabs { tab }
                            }
                            AddButton { tab }
                        }
                    }
                    match tab() {
                        Tab::Online | Tab::All => rsx! {
                            Friends {
                                is_online: tab() == Tab::Online,
                                onall: move |()| tab.set(Tab::All),
                                onadd: move |()| tab.set(Tab::Add),
                            }
                        },
                        Tab::Pending => rsx! {
                            Requests { onadd: move |()| tab.set(Tab::Add) }
                        },
                        Tab::Add => rsx! {
                            Add {}
                        },
                    }
                }
            }
        }
    }
}

/// How many ask to be friends and wait for an answer.
pub(crate) fn use_asking() -> u32 {
    let asking = use_view(|world| world.askers().count()).unwrap_or_default();
    u32::try_from(asking).unwrap_or(u32::MAX)
}

/// The lists there are, and how many are in them.
#[component]
fn Tabs(tab: Signal<Tab>) -> Element {
    let texts = use_texts();
    let is_pocket = use_layout().is_pocket();
    let (online, all) = use_view(list::count).unwrap_or_default();
    let asking = use_asking();
    rsx! {
        for (own , name) in TABS {
            button {
                key: "{name}",
                r#type: "button",
                class: "page-tab",
                class: if is_pocket { "flex-1" },
                class: if tab() == own { "page-tab-on" } else { "page-tab-off" },
                "aria-pressed": "{tab() == own}",
                onclick: move |_| tab.set(own),
                {texts.get(name)}
                match own {
                    Tab::Pending if asking > 0 => rsx! {
                        span { class: "min-w-[18px] px-1.5 py-0.5 rounded-full bg-notification text-surface-base text-[11px] font-bold leading-none text-center",
                            {shortened(asking)}
                        }
                    },
                    Tab::Online | Tab::All => rsx! {
                        span { class: "text-xs text-txt-tertiary tabular-nums",
                            if own == Tab::All {
                                "{all}"
                            } else {
                                "{online}"
                            }
                        }
                    },
                    _ => rsx! {},
                }
            }
        }
    }
}

#[component]
fn AddButton(tab: Signal<Tab>) -> Element {
    let texts = use_texts();
    let is_open = tab() == Tab::Add;
    rsx! {
        button {
            r#type: "button",
            class: "btn btn-small flex-shrink-0 whitespace-nowrap",
            class: if is_open { "page-tab-on" } else { "btn-primary" },
            "aria-pressed": "{is_open}",
            onclick: move |_| tab.set(Tab::Add),
            Icon { shape: ADD, size: 16 }
            {texts.get("social:tabs.add")}
        }
    }
}
