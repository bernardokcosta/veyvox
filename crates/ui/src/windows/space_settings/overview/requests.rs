use std::collections::BTreeSet;

use dioxus::prelude::*;
use veyvox_domain::ids::{ItemId, SpaceId};
use veyvox_locale::DateStyle;
use veyvox_protocol::{JoinRequest, spaces::Decision};

use crate::{
    account::{use_api, use_view},
    parts::{Avatar, Icon, shapes::CLOSE},
    texts::use_texts,
    windows::space_parts::SmallTitle,
};

/// Who wants to be let in, for whoever decides.
#[component]
pub(super) fn Requests(space: SpaceId) -> Element {
    const ACCEPT: &str = "M9 16.17L4.83 12l-1.42 1.41L9 19 21 7l-1.41-1.41z";
    let texts = use_texts();
    let api = use_api();
    let mut requests = use_signal(|| None::<Vec<JoinRequest>>);
    // An answer from before a decision still has the request in it.
    let mut decided = use_signal(BTreeSet::<ItemId>::new);
    let mut problem = use_signal(|| None::<String>);
    let mut turn = use_signal(|| 0_u32);
    let askings = use_view(move |world| world.askings(space));
    // Again whenever somebody asks, or was let in by another manager.
    use_effect(use_reactive!(|askings| {
        let _ = askings;
        let now = turn.peek().wrapping_add(1);
        turn.set(now);
        let Some(api) = api.peek().clone() else {
            return;
        };
        spawn(async move {
            let answer = api.join_requests(space).await;
            if *turn.peek() != now {
                return;
            }
            match answer {
                Ok(all) => requests.set(Some(all)),
                Err(failure) => {
                    problem.set(Some(texts.failure(&failure)));
                    if requests.peek().is_none() {
                        requests.set(Some(Vec::new()));
                    }
                }
            }
        });
    }));
    let decide = use_callback(move |(id, decision): (ItemId, Decision)| {
        let Some(api) = api.peek().clone() else {
            return;
        };
        problem.set(None);
        spawn(async move {
            match api.decide_join_request(space, id, decision).await {
                Ok(()) => {
                    decided.write().insert(id);
                }
                Err(failure) => problem.set(Some(texts.failure(&failure))),
            }
        });
    });
    let waiting = requests().map(|mut all| {
        all.retain(|request| !decided.read().contains(&request.id));
        all
    });
    rsx! {
        div { class: "pt-4 border-t border-border-soft",
            SmallTitle { text: texts.get("spaces:settings.access.requests.title") }
            if let Some(problem) = problem() {
                div { class: "mb-2 p-2 bg-accent-rose/10 border border-accent-rose/30 rounded text-txt-danger text-xs",
                    {problem}
                }
            }
            match waiting {
                None => rsx! {
                    div { class: "text-sm text-txt-tertiary", {texts.get("common:states.loading")} }
                },
                Some(all) if all.is_empty() => rsx! {
                    div { class: "text-sm text-txt-tertiary", {texts.get("spaces:settings.access.requests.empty")} }
                },
                Some(all) => rsx! {
                    div { class: "space-y-2 max-h-[240px] overflow-y-auto scrollbar-thin",
                        for request in all {
                            div {
                                key: "{request.id}",
                                class: "flex items-start gap-3 p-2.5 rounded bg-surface-base",
                                Asker { request: request.clone() }
                                div { class: "flex items-center gap-1 flex-shrink-0",
                                    button {
                                        r#type: "button",
                                        class: "p-1.5 rounded text-status-online hover:bg-status-online/20 transition-colors touch:p-2.5",
                                        title: texts.get("common:actions.accept"),
                                        "aria-label": texts.get("common:actions.accept"),
                                        onclick: move |_| decide.call((request.id, Decision::Accept)),
                                        Icon { shape: ACCEPT, size: 16 }
                                    }
                                    button {
                                        r#type: "button",
                                        class: "p-1.5 rounded text-txt-danger hover:bg-accent-rose/20 transition-colors touch:p-2.5",
                                        title: texts.get("common:actions.decline"),
                                        "aria-label": texts.get("common:actions.decline"),
                                        onclick: move |_| decide.call((request.id, Decision::Decline)),
                                        Icon { shape: CLOSE, size: 16 }
                                    }
                                }
                            }
                        }
                    }
                },
            }
        }
    }
}

/// Who asks, and what they wrote.
#[component]
fn Asker(request: JoinRequest) -> Element {
    let texts = use_texts();
    let user = request.user;
    let username = user.as_ref().map(|user| user.username.clone());
    let name = user.as_ref().map_or_else(
        || texts.get("common:states.unknown"),
        |user| user.shown_name().to_owned(),
    );
    rsx! {
        Avatar {
            picture: user.as_ref().and_then(|user| user.avatar.clone()),
            name: name.clone(),
            id: "{request.user_id}",
            color: user.and_then(|user| user.avatar_color),
            size: 32,
        }
        div { class: "flex-1 min-w-0",
            div { class: "flex items-center gap-1.5",
                span { class: "text-sm font-medium text-txt-primary truncate", {name} }
                if let Some(username) = username {
                    span { class: "text-xs text-txt-tertiary", "@{username}" }
                }
            }
            if let Some(message) = request.message {
                p {
                    class: "text-xs text-txt-secondary mt-0.5 break-words max-h-8 overflow-hidden",
                    title: message,
                    {message.clone()}
                }
            }
            span { class: "text-[10px] text-txt-tertiary", {texts.date(request.created_at, DateStyle::Numeric)} }
        }
    }
}
