use std::time::Duration;

use dioxus::prelude::*;
use veyvox_client::time::sleep;
use veyvox_protocol::User;

use crate::{
    layers::{Dialog, focus},
    parts::Avatar,
    people::use_people,
    texts::use_texts,
};

/// Nobody is asked for before somebody stops writing for this long.
const PAUSE: Duration = Duration::from_millis(300);
/// The server finds nobody with less.
const SHORTEST: usize = 2;

/// With whom to talk.
#[component]
pub(in super::super) fn NewConversation() -> Element {
    let texts = use_texts();
    let people = use_people();
    let mut written = use_signal(String::new);
    let mut found = use_signal(Vec::<User>::new);
    let mut is_busy = use_signal(|| false);
    // An answer to anything but the last question is not shown.
    let mut turn = use_signal(|| 0_u32);
    let write = move |text: String| {
        let asked = turn.peek().wrapping_add(1);
        turn.set(asked);
        let question = text.trim().to_owned();
        written.set(text);
        found.set(Vec::new());
        let api = people.desk.account.peek().clone();
        let api = api.filter(|_| question.chars().count() >= SHORTEST);
        is_busy.set(api.is_some());
        let Some(api) = api else {
            return;
        };
        spawn(async move {
            sleep(PAUSE).await;
            if *turn.peek() != asked {
                return;
            }
            // Whoever is not found is not there: a failure says no more to somebody.
            let answer = api.find_people(&question).await.unwrap_or_default();
            if *turn.peek() == asked {
                found.set(answer);
                is_busy.set(false);
            }
        });
    };
    let has_question = written.read().trim().chars().count() >= SHORTEST;
    let note = "py-4 text-center text-txt-tertiary text-[14px]";
    rsx! {
        Dialog {
            title: texts.get("dm:newDm.title"),
            onclose: move |()| people.windows.close(),
            div { class: "space-y-3",
                input {
                    r#type: "text",
                    class: "input-search w-full py-2 text-[14px]",
                    placeholder: texts.get("dm:newDm.searchPlaceholder"),
                    "aria-label": texts.get("dm:newDm.searchPlaceholder"),
                    value: "{written}",
                    onmounted: move |event| focus(&event),
                    oninput: move |event| {
                        let mut write = write;
                        write(event.value());
                    },
                }
                div { class: "max-h-[300px] overflow-y-auto space-y-[2px]",
                    if is_busy() {
                        div { class: note, {texts.get("dm:search.searching")} }
                    } else if has_question && found.read().is_empty() {
                        div { class: note, {texts.get("dm:newDm.noUsers")} }
                    }
                    for user in found() {
                        Row { key: "{user.id}", user }
                    }
                }
            }
        }
    }
}

#[component]
fn Row(user: User) -> Element {
    let people = use_people();
    let id = user.id;
    let name = user.shown_name().to_owned();
    rsx! {
        button {
            r#type: "button",
            class: "w-full flex items-center gap-3 px-3 py-2 rounded-[4px] hover:bg-interactive-hover transition-colors text-left touch:min-h-10",
            onclick: move |_| people.write_to(id, move || people.windows.close()),
            Avatar {
                picture: user.avatar,
                name: name.clone(),
                id: id.to_string(),
                color: user.avatar_color,
                size: 36,
                status: Some(user.status),
            }
            div { class: "flex-1 min-w-0",
                div { class: "text-[14px] font-medium text-txt-primary truncate", {name} }
                div { class: "text-[12px] text-txt-tertiary truncate", "@{user.username}" }
            }
        }
    }
}
