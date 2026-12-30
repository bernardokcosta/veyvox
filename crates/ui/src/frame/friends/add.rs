//! Finding people, and asking somebody whose name is known.

use std::time::Duration;

use dioxus::prelude::*;
use veyvox_client::api::Api;
use veyvox_client::time::sleep;
use veyvox_locale::Piece;
use veyvox_protocol::{Stranger, User};

use super::{
    PERSON,
    found::{Found, FoundCard},
};
use crate::{
    account::Account,
    parts::{Icon, Spinner, shapes},
    people::use_people,
    texts::use_texts,
};

const ADD: &str = "M15 12c2.21 0 4-1.79 4-4s-1.79-4-4-4-4 1.79-4 4 1.79 4 4 4zm-9-2V7H4v3H1v2h3v3h2v-3h3v-2H6zm9 4c-2.67 0-8 1.34-8 4v2h16v-2c0-2.66-5.33-4-8-4z";
const COMPASS: &str = "M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm0 18c-4.41 0-8-3.59-8-8s3.59-8 8-8 8 3.59 8 8-3.59 8-8 8zm-5.5-2.5l7.51-3.49L17.5 6.5 9.99 9.99 6.5 17.5zm5.5-6.6c.61 0 1.1.49 1.1 1.1s-.49 1.1-1.1 1.1-1.1-.49-1.1-1.1.49-1.1 1.1-1.1z";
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
        div { class: "flex-1 overflow-y-auto",
            div { class: "p-6 pb-4",
                div { class: "flex items-center gap-2 mb-2",
                    Icon { shape: ADD, size: 20, class: "text-txt-tertiary" }
                    h2 { class: "text-base font-bold text-txt-primary", {texts.get("social:add.title")} }
                }
                div { class: "relative mb-4",
                    input {
                        r#type: "text",
                        class: "input-search w-full px-4 py-3 rounded-lg",
                        placeholder: texts.get("social:add.placeholder"),
                        "aria-label": texts.get("social:add.placeholder"),
                        value: "{query}",
                        oninput: move |event| query.set(event.value()),
                    }
                    if !query.read().is_empty() {
                        button {
                            r#type: "button",
                            class: "absolute right-2 top-1/2 -translate-y-1/2 text-txt-tertiary hover:text-txt-secondary",
                            onclick: move |_| query.set(String::new()),
                            Icon { shape: shapes::CLOSE, size: 14 }
                        }
                    }
                }
                if can_be_asked(&name.read()) {
                    Direct { name: name(), onasked: move |()| query.set(String::new()) }
                }
            }
            div { class: "px-6 pb-6",
                if !is_search {
                    div { class: "flex items-center gap-2 mb-4",
                        Icon { shape: COMPASS, size: 18, class: "text-txt-tertiary" }
                        span { class: "text-xs font-semibold tracking-wider text-txt-tertiary",
                            {texts.get("social:add.discover")}
                        }
                    }
                }
                if !people.is_empty() {
                    div { class: "card-grid",
                        for person in people {
                            FoundCard { key: "{person.id}", person: person.clone() }
                        }
                    }
                } else if !is_done {
                    div { class: "flex items-center justify-center h-32", Spinner {} }
                } else {
                    div { class: "flex flex-col items-center justify-center h-32 opacity-60",
                        Icon { shape: PERSON, size: 36, class: "text-txt-tertiary mb-2" }
                        p { class: "text-txt-tertiary text-sm",
                            if is_search {
                                {texts.get("social:add.noSearchResults")}
                            } else {
                                {texts.get("social:add.noDiscoverable")}
                            }
                        }
                    }
                }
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
        div { class: "bg-surface-input rounded-lg p-3 mb-4 flex items-center gap-3",
            Icon { shape: ADD, size: 18, class: "text-txt-tertiary flex-shrink-0" }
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
                class: "px-3 py-1.5 rounded-md bg-accent-primary hover:bg-accent-primary-hover text-white text-sm font-medium transition-colors disabled:opacity-50 flex-shrink-0 touch:min-h-10",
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
