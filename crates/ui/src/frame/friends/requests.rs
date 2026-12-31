//! Who wants to be a friend, and whom one asked.

use dioxus::prelude::*;
use veyvox_client::world::World;
use veyvox_domain::ids::{ItemId, UserId};
use veyvox_protocol::RequestStatus;

use super::{
    ADD, TICK,
    parts::{Nothing, Person, Section, use_shown},
};
use crate::{
    account::use_view,
    layout::use_layout,
    parts::{Icon, shapes},
    people::{Mood, Step, use_people},
    texts::use_texts,
};

/// A request that waits for an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Request {
    id: ItemId,
    /// The other one.
    user: UserId,
    /// Whether they asked.
    is_theirs: bool,
}

fn requests(world: &World) -> Vec<Request> {
    let me = world.me().id;
    let waiting = world
        .requests()
        .filter(|request| request.status == RequestStatus::Pending);
    waiting
        .map(|request| {
            let is_theirs = request.to_id == me;
            Request {
                id: request.id,
                user: if is_theirs {
                    request.from_id
                } else {
                    request.to_id
                },
                is_theirs,
            }
        })
        .collect()
}

/// The ones to answer, then the own ones.
#[component]
pub(super) fn Requests(onadd: Callback<()>) -> Element {
    let texts = use_texts();
    let shown = use_view(requests).unwrap_or_default();
    if shown.is_empty() {
        return rsx! {
            Nothing { mood: Mood::Sleeping, text: texts.get("social:empty.pending"),
                button {
                    r#type: "button",
                    class: "btn btn-quiet",
                    onclick: move |_| onadd.call(()),
                    Icon { shape: ADD, size: 18 }
                    {texts.get("social:tabs.add")}
                }
            }
        };
    }

    let (theirs, own): (Vec<_>, Vec<_>) = shown.into_iter().partition(|it| it.is_theirs);
    let sections = [
        ("social:sections.received", theirs),
        ("social:sections.sent", own),
    ];
    rsx! {
        for (title , requests) in sections.into_iter().filter(|(_, requests)| !requests.is_empty()) {
            Section { key: "{title}", title: Some(texts.fill(title, &[("n", &requests.len())])),
                for request in requests {
                    RequestRow { key: "{request.id}", request }
                }
            }
        }
    }
}

#[component]
fn RequestRow(request: Request) -> Element {
    let texts = use_texts();
    let people = use_people();
    let is_pocket = use_layout().is_pocket();
    let Some(shown) = use_shown(request.user) else {
        return rsx! {};
    };
    let take = move |step: Step| people.desk.request(move |api| step.take(api));
    let id = request.id;
    let username = shown.username.clone();
    rsx! {
        div { class: "flex items-center gap-3 px-2.5 py-2 min-h-[60px] rounded-lg",
            Person {
                id: request.user,
                shown,
                line: rsx! {
                    div { class: "text-xs text-txt-tertiary truncate", "@{username}" }
                },
                if !request.is_theirs {
                    button {
                        r#type: "button",
                        class: "btn btn-small btn-quiet",
                        title: texts.get("social:request.cancel"),
                        onclick: move |_| take(Step::Cancel(id)),
                        {texts.get("common:actions.cancel")}
                    }
                } else if is_pocket {
                    button {
                        r#type: "button",
                        class: "btn-icon btn-primary",
                        title: texts.get("common:actions.accept"),
                        onclick: move |_| take(Step::Answer(id, true)),
                        Icon { shape: TICK, size: 20 }
                    }
                    button {
                        r#type: "button",
                        class: "btn-icon btn-quiet",
                        title: texts.get("common:actions.decline"),
                        onclick: move |_| take(Step::Answer(id, false)),
                        Icon { shape: shapes::CLOSE, size: 16 }
                    }
                } else {
                    button {
                        r#type: "button",
                        class: "btn btn-small btn-primary",
                        onclick: move |_| take(Step::Answer(id, true)),
                        {texts.get("common:actions.accept")}
                    }
                    button {
                        r#type: "button",
                        class: "btn btn-small btn-quiet",
                        onclick: move |_| take(Step::Answer(id, false)),
                        {texts.get("common:actions.decline")}
                    }
                }
            }
        }
    }
}
