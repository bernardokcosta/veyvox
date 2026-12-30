//! Looking for messages in a conversation, behind a button of its header.

use std::time::Duration;

use dioxus::prelude::*;
use veyvox_client::time::sleep;
use veyvox_client::{
    api::{Kind, Search},
    world::World,
};
use veyvox_domain::ids::{ConversationId, MessageId};
use veyvox_protocol::{Contained, FoundMessages, Message, MessageKind, is_sticker};

use super::{Jump, people::Head, use_talk};
use crate::{
    account::{Account, use_view},
    clock::use_when,
    layers::{Align, At, Floating, Handle, Side, focus},
    parts::{Avatar, HeaderButton, Icon, Select, Spinner, shapes},
    text::{
        emoji::{with_emojis, with_emojis_in_source},
        marked::marked,
    },
    texts::use_texts,
    wording::event_sentence,
};

const OPEN: &str = "M10 17l5-5-5-5v10z";
const CLIP: &str = "M16.5 6v11.5c0 2.21-1.79 4-4 4s-4-1.79-4-4V5c0-1.38 1.12-2.5 2.5-2.5s2.5 1.12 2.5 2.5v10.5c0 .55-.45 1-1 1s-1-.45-1-1V6H9v9.5c0 1.38 1.12 2.5 2.5 2.5s2.5-1.12 2.5-2.5V5c0-2.21-1.79-4-4-4S6 2.79 6 5v12.5c0 3.04 2.46 5.5 5.5 5.5s5.5-2.46 5.5-5.5V6h-1.5z";
/// Nothing is looked for before somebody stops writing for this long.
const PAUSE: Duration = Duration::from_millis(300);
/// How a day is written. There is no calendar to pick one from.
const EXAMPLE_DAY: &str = "2026-01-31";

/// Opens the search.
#[component]
pub(super) fn SearchButton() -> Element {
    let texts = use_texts();
    let talk = use_talk();
    let jump = use_context::<Jump>();
    let mut open = use_signal(|| None::<Handle>);
    let mut button = use_signal(|| None::<Handle>);
    let kind = talk.rights.read().kind;
    rsx! {
        HeaderButton {
            shape: shapes::SEARCH,
            name: texts.get("common:actions.search"),
            is_open: open.read().is_some(),
            onmounted: move |handle| button.set(Some(handle)),
            onclick: move |()| {
                let next = button().filter(|_| open.peek().is_none());
                open.set(next);
            },
        }
        if let (Some(at), Some(kind)) = (open(), kind) {
            Popover {
                at,
                kind,
                place: talk.place,
                onpick: move |id| {
                    jump.to(id);
                    open.set(None);
                },
                onclose: move |()| open.set(None),
            }
        }
    }
}

/// What was found so far.
#[derive(Debug, Clone, Default, PartialEq)]
struct Found {
    messages: Vec<Message>,
    total: usize,
}

impl Found {
    fn add(&mut self, page: FoundMessages) {
        self.total = page.total_count;
        self.messages.extend(page.results);
    }

    fn missing(&self) -> usize {
        self.total.saturating_sub(self.messages.len())
    }
}

/// The day as the server reads it, or nothing until it is one.
fn day(written: &str) -> String {
    let mut parts = written.trim().split('-');
    let mut part = |length: usize, most: u32| {
        let part = parts.next().filter(|part| part.len() == length);
        let number = part.and_then(|part| part.parse::<u32>().ok());
        number.is_some_and(|number| (1..=most).contains(&number))
    };
    let is_day = part(4, 9999) && part(2, 12) && part(2, 31);
    if is_day && parts.next().is_none() {
        written.trim().to_owned()
    } else {
        String::new()
    }
}

#[component]
fn Popover(
    at: Handle,
    kind: Kind,
    place: ConversationId,
    onpick: Callback<MessageId>,
    onclose: Callback<()>,
) -> Element {
    let texts = use_texts();
    let account: Account = use_context();
    let mut search = use_signal(Search::default);
    let mut has_filters = use_signal(|| false);
    let mut found = use_signal(Found::default);
    let mut is_busy = use_signal(|| false);
    // An answer to anything but the last question is not shown.
    let mut turn = use_signal(|| 0_u32);
    let mut ask = move |from: usize, pause: Duration| {
        let asked = turn.peek().wrapping_add(1);
        turn.set(asked);
        let question = search.peek().clone();
        let question = Search {
            before: day(&question.before),
            after: day(&question.after),
            from: question.from.trim().to_owned(),
            ..question
        };
        let api = account.peek().clone().filter(|_| !question.is_empty());
        let Some(api) = api else {
            is_busy.set(false);
            found.set(Found::default());
            return;
        };
        is_busy.set(true);
        spawn(async move {
            sleep(pause).await;
            if *turn.peek() != asked {
                return;
            }
            let answer = api.search_messages(kind, place, &question, from).await;
            if *turn.peek() != asked {
                return;
            }
            is_busy.set(false);
            match answer {
                Ok(page) => {
                    let mut found = found.write();
                    if from == 0 {
                        *found = Found::default();
                    }
                    found.add(page);
                }
                Err(error) => tracing::warn!(?error, "the search failed"),
            }
        });
    };
    let mut change = move |change: Box<dyn FnOnce(&mut Search)>| {
        change(&mut search.write());
        ask(0, PAUSE);
    };

    let shown = search.read();
    let messages = found.read();
    let count = messages.messages.len();
    rsx! {
        Floating {
            at: At::Element(at),
            side: Side::Below,
            align: Align::Center,
            ondismiss: onclose,
            div {
                role: "dialog",
                "aria-label": texts.get("common:actions.search"),
                class: "w-[420px] max-h-[500px] glass rounded-lg shadow-xl flex flex-col animate-fade-in",
                div { class: "p-3 border-b border-tint/[0.07]",
                    div { class: "flex items-center gap-2 bg-surface-input rounded-lg px-3 py-2 border border-tint/[0.06] shadow-input",
                        Icon { shape: shapes::SEARCH, size: 16, class: "text-txt-tertiary flex-shrink-0" }
                        input {
                            r#type: "text",
                            class: "input-embedded flex-1 text-[14px]",
                            placeholder: texts.get("search:input.placeholder"),
                            "aria-label": texts.get("search:input.placeholder"),
                            value: "{shown.text}",
                            onmounted: move |event| focus(&event),
                            oninput: move |event| change(Box::new(move |search| search.text = event.value())),
                        }
                        if !shown.text.is_empty() {
                            button {
                                r#type: "button",
                                class: "text-txt-tertiary hover:text-txt-primary transition-colors touch-hit",
                                onclick: move |_| change(Box::new(|search| search.text.clear())),
                                Icon { shape: shapes::CLOSE, size: 14 }
                            }
                        }
                    }
                    button {
                        r#type: "button",
                        "aria-expanded": "{has_filters}",
                        class: "mt-2 text-[12px] text-txt-tertiary hover:text-txt-secondary transition-colors flex items-center gap-1",
                        onclick: move |_| has_filters.toggle(),
                        Icon {
                            shape: OPEN,
                            size: 12,
                            class: if has_filters() { "transition-transform rotate-90" } else { "transition-transform" },
                        }
                        {texts.get("search:filters.toggle")}
                        if shown.is_filtered() {
                            span { class: "w-1.5 h-1.5 rounded-full bg-accent-primary" }
                        }
                    }
                    if has_filters() {
                        div { class: "mt-2 grid grid-cols-2 gap-2",
                            Filter { label: texts.get("search:filters.from.label"),
                                Field {
                                    name: texts.get("search:filters.from.label"),
                                    value: shown.from.clone(),
                                    placeholder: texts.get("search:filters.from.placeholder"),
                                    onchange: move |text| change(Box::new(move |search| search.from = text)),
                                }
                            }
                            Filter { label: texts.get("search:filters.has.label"),
                                Select::<Option<Contained>> {
                                    value: shown.has,
                                    class: "input-search w-full px-2 py-1 text-[13px]",
                                    name: texts.get("search:filters.has.label"),
                                    choices: vec![
                                        (None, texts.get("search:filters.has.any")),
                                        (Some(Contained::File), texts.get("search:filters.has.file")),
                                        (Some(Contained::Image), texts.get("search:filters.has.image")),
                                        (Some(Contained::Link), texts.get("search:filters.has.link")),
                                    ],
                                    onchange: move |has| change(Box::new(move |search| search.has = has)),
                                }
                            }
                            Filter { label: texts.get("search:filters.before.label"),
                                Field {
                                    name: texts.get("search:filters.before.label"),
                                    value: shown.before.clone(),
                                    placeholder: EXAMPLE_DAY,
                                    onchange: move |text| change(Box::new(move |search| search.before = text)),
                                }
                            }
                            Filter { label: texts.get("search:filters.after.label"),
                                Field {
                                    name: texts.get("search:filters.after.label"),
                                    value: shown.after.clone(),
                                    placeholder: EXAMPLE_DAY,
                                    onchange: move |text| change(Box::new(move |search| search.after = text)),
                                }
                            }
                        }
                    }
                }
                div { class: "flex-1 overflow-y-auto overflow-x-hidden min-h-0",
                    if count > 0 {
                        div { class: "px-3 py-2 text-[11px] text-txt-tertiary font-medium",
                            {texts.count("search:results.count", messages.total as u64)}
                        }
                        for message in messages.messages.iter() {
                            Result {
                                key: "{message.id}",
                                message: message.clone(),
                                wanted: shown.text.clone(),
                                onpick,
                            }
                        }
                        if messages.missing() > 0 {
                            div { class: "px-3 py-2 border-t border-tint/[0.07]",
                                button {
                                    r#type: "button",
                                    class: "w-full py-1.5 text-[13px] text-accent-primary hover:text-accent-primary-hover transition-colors font-medium disabled:opacity-50 touch:min-h-10",
                                    disabled: is_busy(),
                                    onclick: move |_| ask(count, Duration::ZERO),
                                    if is_busy() {
                                        {texts.get("common:states.loading")}
                                    } else {
                                        {texts.fill("search:results.loadMore", &[("remaining", &messages.missing())])}
                                    }
                                }
                            }
                        }
                    } else if shown.is_empty() {
                        div { class: "py-8 px-4 text-center text-txt-tertiary text-[13px]",
                            {texts.get("search:results.hint")}
                        }
                    } else if is_busy() {
                        Spinner { size: 24, class: "py-8 text-txt-tertiary" }
                    } else {
                        div { class: "flex flex-col items-center justify-center py-8 px-4 text-center",
                            Icon { shape: shapes::SEARCH, size: 40, class: "text-txt-tertiary/50 mb-2" }
                            span { class: "text-txt-tertiary text-[13px]", {texts.get("search:results.empty")} }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn Filter(label: String, children: Element) -> Element {
    rsx! {
        div {
            span { class: "text-[11px] text-txt-tertiary font-medium mb-1 block", {label} }
            {children}
        }
    }
}

#[component]
fn Field(name: String, value: String, placeholder: String, onchange: Callback<String>) -> Element {
    rsx! {
        input {
            r#type: "text",
            class: "input-search w-full px-2 py-1 text-[13px]",
            "aria-label": name,
            value: "{value}",
            placeholder,
            oninput: move |event| onchange.call(event.value()),
        }
    }
}

#[component]
fn Result(message: ReadSignal<Message>, wanted: String, onpick: Callback<MessageId>) -> Element {
    let texts = use_texts();
    let head = use_view(move |world: &World| Head::of(world, &message.read()));
    let shown = message.read();
    let when = use_when(shown.created_at);
    let Some(head) = head else {
        return rsx! {};
    };
    let id = shown.id;
    let content = shown.content.as_deref().unwrap_or_default();
    let text = if shown.kind == MessageKind::System {
        let event = serde_json::from_str(content).ok();
        event_sentence(event.as_ref(), &head.named.name, texts)
    } else if is_sticker(content) {
        texts.get("chat:stickers.sticker")
    } else {
        with_emojis_in_source(content)
    };
    let files = shown.attachments.len();
    rsx! {
        button {
            r#type: "button",
            class: "w-full px-3 py-2.5 hover:bg-interactive-hover transition-colors text-left flex items-start gap-2.5 touch:min-h-10",
            onclick: move |_| onpick.call(id),
            div { class: "flex-shrink-0 mt-0.5",
                Avatar {
                    picture: head.picture,
                    name: head.named.name.clone(),
                    id: head.id,
                    color: head.color,
                    size: 28,
                }
            }
            div { class: "flex-1 min-w-0",
                div { class: "flex items-baseline gap-1.5",
                    span { class: "text-[13px] font-semibold text-txt-primary truncate", {head.named.name} }
                    span { class: "text-[10px] text-txt-tertiary flex-shrink-0", {when} }
                }
                div { class: "text-[13px] text-txt-secondary leading-[1.4] line-clamp-2 mt-0.5",
                    for (index , (part , is_wanted)) in marked(&text, &with_emojis(&wanted)).into_iter().enumerate() {
                        span {
                            key: "{index}",
                            class: if is_wanted { "bg-accent-primary/30 text-txt-primary rounded-sm" },
                            {part}
                        }
                    }
                }
                if files > 0 {
                    div { class: "flex items-center gap-1 mt-1 text-[11px] text-txt-tertiary",
                        Icon { shape: CLIP, size: 12 }
                        {texts.count("search:results.attachments", files as u64)}
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::day;

    #[rstest]
    #[case("2026-01-31", "2026-01-31")]
    #[case(" 2026-12-01 ", "2026-12-01")]
    #[case::not_finished("2026-01-3", "")]
    #[case::no_such_month("2026-13-01", "")]
    #[case::too_much("2026-01-31-01", "")]
    #[case::words("yesterday", "")]
    fn only_a_whole_day_is_looked_for(#[case] written: &str, #[case] asked: &str) {
        assert_eq!(day(written), asked);
    }
}
