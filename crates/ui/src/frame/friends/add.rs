//! Finding people, and asking somebody whose name is known.

use std::time::Duration;

use dioxus::prelude::*;
use veyvox_client::api::Api;
use veyvox_client::time::sleep;
use veyvox_locale::Piece;
use veyvox_protocol::{Stranger, User};

use super::{
    ADD,
    found::{Found, FoundCard},
    list::Search,
    parts::Nothing,
};
use crate::{
    account::{Account, use_view},
    host::use_host,
    parts::Spinner,
    people::{Mood, use_people},
    texts::use_texts,
};

/// Nobody is looked for before somebody stops writing for this long.
const PAUSE: Duration = Duration::from_millis(300);

/// Whether this can be a name to sign in with. One can have an `@` in it, but not at an end.
fn can_be_asked(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('@') && !name.ends_with('@')
}

/// Whoever has this in their name, or without one those who want to be found.
async fn look_for(api: Api, name: &str) -> Vec<Found> {
    if name.is_empty() {
        let people = api.discover_people().await;
        let users = people.map_or_default(|people| people.users);
        users.into_iter().map(|it: Stranger| it.into()).collect()
    } else {
        let users: Vec<User> = api.find_people(name).await.unwrap_or_default();
        users.into_iter().map(Into::into).collect()
    }
}

#[component]
pub(super) fn Add() -> Element {
    let texts = use_texts();
    let account: Account = use_context();
    let mut query = use_signal(String::new);
    let name = use_memo(move || query.read().trim().to_owned());
    // For which name the ones below were found.
    let mut found = use_signal(|| None::<(String, Vec<Found>)>);
    use_resource(move || {
        let name = name();
        let api = account.read().clone();
        async move {
            let Some(api) = api else {
                return;
            };
            if !name.is_empty() {
                sleep(PAUSE).await;
            }
            let people = look_for(api, &name).await;
            found.set(Some((name, people)));
        }
    });

    let is_search = !name.read().is_empty();
    let shown = found.read();
    let same_kind = shown
        .as_ref()
        .filter(|(asked, _)| asked.is_empty() != is_search);
    let is_done = same_kind.is_some_and(|(asked, _)| *asked == *name.read());
    let people = same_kind.map_or(&[][..], |(_, people)| people.as_slice());
    rsx! {
        div { class: "card p-4 space-y-3",
            h2 { class: "text-base font-semibold text-txt-primary", {texts.get("social:add.title")} }
            Search {
                shape: ADD,
                query: query(),
                placeholder: texts.get("social:add.placeholder"),
                onchange: move |text| query.set(text),
            }
            if can_be_asked(&name.read()) {
                Direct { name: name(), onasked: move |()| query.set(String::new()) }
            } else {
                OwnName {}
            }
        }
        section {
            if !is_search {
                h2 { class: "text-[11px] font-semibold text-txt-tertiary uppercase tracking-wider mb-1.5 px-1",
                    {texts.get("social:add.discover")}
                }
            }
            if !people.is_empty() {
                div { class: "card-grid",
                    for person in people {
                        FoundCard { key: "{person.id}", person: person.clone() }
                    }
                }
            } else if !is_done {
                div { class: "flex items-center justify-center h-32 text-txt-tertiary", Spinner {} }
            } else {
                Nothing {
                    mood: Mood::Lonely,
                    text: texts.get(if is_search { "social:add.noSearchResults" } else { "social:add.noDiscoverable" }),
                }
            }
        }
    }
}

/// The name others need to ask for friendship, to be given to them.
#[component]
fn OwnName() -> Element {
    let texts = use_texts();
    let people = use_people();
    let host = use_host();
    let Some(name) = use_view(|world| world.me().username.clone()) else {
        return rsx! {};
    };
    rsx! {
        div { class: "panel flex items-center gap-3",
            div { class: "flex-1 min-w-0",
                div { class: "text-sm font-semibold text-txt-primary truncate", "@{name}" }
                div { class: "text-xs text-txt-tertiary mt-0.5", {texts.get("social:add.own")} }
            }
            button {
                r#type: "button",
                class: "btn btn-small btn-quiet flex-shrink-0",
                onclick: move |_| {
                    host.copy(name.clone());
                    people.say_done(texts.get("common:actions.copied"));
                },
                {texts.get("common:actions.copy")}
            }
        }
    }
}

/// Asks somebody by the name they sign in with, whether they can be found or not.
#[component]
fn Direct(name: ReadSignal<String>, onasked: Callback<()>) -> Element {
    let texts = use_texts();
    let people = use_people();
    let mut is_busy = use_signal(|| false);
    let pieces = texts.pieces("social:add.direct", &[("handle", &name.read().as_str())]);
    rsx! {
        div { class: "panel flex items-center gap-3",
            div { class: "flex-1 min-w-0 text-sm text-txt-secondary break-words",
                for piece in pieces {
                    match piece {
                        Piece::Text(text) => rsx! {
                            {text}
                        },
                        Piece::Break => rsx! {},
                        Piece::Tagged(_, text) => rsx! {
                            span { class: "font-semibold text-txt-primary", {text} }
                        },
                    }
                }
            }
            button {
                r#type: "button",
                class: "btn btn-small btn-primary flex-shrink-0",
                disabled: is_busy(),
                onclick: move |_| {
                    let Some(api) = people.desk.account.peek().clone() else {
                        return;
                    };
                    is_busy.set(true);
                    spawn(async move {
                        match api.ask_friend(&name()).await {
                            Ok(_) => {
                                people.say_done(texts.get("social:request.sent"));
                                onasked.call(());
                            }
                            Err(failure) => people.toasts.warn(texts.failure(&failure)),
                        }
                        is_busy.set(false);
                    });
                },
                if is_busy() {
                    {texts.get("social:request.sending")}
                } else {
                    {texts.get("social:add.sendRequest")}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::a_name("bob", true)]
    #[case::one_from_another_time("bob@example.com", true)]
    #[case::nothing("", false)]
    #[case::only_a_sign("@", false)]
    #[case::a_mention("@bob", false)]
    #[case::not_finished("bob@", false)]
    fn only_what_can_be_a_name_is_asked(#[case] name: &str, #[case] can_be: bool) {
        assert_eq!(can_be_asked(name), can_be);
    }
}
