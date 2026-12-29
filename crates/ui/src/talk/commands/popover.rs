//! The list over the field: commands, their steps, the names of values, and values.

use std::rc::Rc;

use dioxus::{
    html::{ScrollBehavior, ScrollLogicalPosition, ScrollToOptions},
    prelude::*,
};
use veyvox_client::commands::{Offer, Row};
use veyvox_protocol::commands::{CommandOption, OptionKind};

use super::{
    Commands, Pressed,
    choices::{Choice, Value},
};
use crate::{
    layout::use_layout,
    parts::{Avatar, BotBadge},
    talk::mentions::{ROW, room, shell},
    texts::use_texts,
};

const NAME: &str = "text-[15px] desktop:text-[14px] font-medium text-txt-primary";
const DETAIL: &str = "text-[12px] text-txt-tertiary truncate";

/// What is offered for `draft`, as wide as the field. `onwrite` gets the draft and the caret
/// when somebody picks something.
#[component]
pub(in crate::talk) fn Popover(
    commands: Commands,
    draft: Memo<String>,
    onwrite: Callback<(String, usize)>,
) -> Element {
    let texts = use_texts();
    let is_pocket = use_layout().is_pocket();
    let choices = commands.choices.read();
    let open = commands.open.read();
    let Some(open) = open.as_ref().filter(|_| !choices.is_empty()) else {
        return rsx! {};
    };
    let title = match &open.offer {
        Offer::Commands { .. } => texts.get("chat:commands.title"),
        Offer::Steps { .. } => texts.get("chat:commands.subcommandsTitle"),
        Offer::Options { .. } => texts.get("chat:commands.optionsTitle"),
        Offer::Values { option, .. } => format!("{}:", option.name),
    };
    let selected = open.selected.min(choices.len() - 1);
    rsx! {
        div { class: "absolute -left-2 -right-2 desktop:left-0 desktop:right-0 bottom-full mb-1 z-[120]",
            div { class: shell(is_pocket),
                div { class: "px-2 py-1.5 text-[11px] font-bold text-txt-tertiary uppercase tracking-wider",
                    {title}
                }
                for (index , choice) in choices.iter().enumerate() {
                    Line {
                        key: "{choice.key()}",
                        choice: choice.clone(),
                        is_selected: index == selected,
                        is_pocket,
                        onpick: move |choice: Choice| {
                            if let Pressed::Wrote(draft, caret) = commands.pick(&choice, &draft.peek()) {
                                onwrite.call((draft, caret));
                            }
                        },
                    }
                }
            }
        }
    }
}

#[component]
fn Line(choice: Choice, is_selected: bool, is_pocket: bool, onpick: Callback<Choice>) -> Element {
    let mut line = use_signal(|| None::<Rc<MountedData>>);
    // Somebody can walk out of the part that is seen.
    use_effect(use_reactive!(|is_selected| {
        if let Some(line) = line().filter(|_| is_selected) {
            spawn(async move {
                let nearest = ScrollToOptions {
                    behavior: ScrollBehavior::Instant,
                    vertical: ScrollLogicalPosition::Nearest,
                    horizontal: ScrollLogicalPosition::Nearest,
                };
                // Fails only if the list is gone already.
                let _ = line.scroll_to_with_options(nearest).await;
            });
        }
    }));
    let picked = choice.clone();
    rsx! {
        div {
            class: "{ROW} {room(is_pocket)}",
            class: if is_selected { "bg-interactive-selected" } else { "hover:bg-interactive-hover" },
            onmounted: move |event| line.set(Some(event.data())),
            // Not a click: that comes after the field lost the caret.
            onmousedown: move |event| {
                event.prevent_default();
                onpick.call(picked.clone());
            },
            match choice {
                Choice::Command(row) => rsx! {
                    CommandLine { row, is_pocket }
                },
                Choice::Step(step) => rsx! {
                    StepLine { step }
                },
                Choice::Option(option) => rsx! {
                    OptionLine { option }
                },
                Choice::Value(value) => rsx! {
                    ValueLine { value }
                },
            }
        }
    }
}

#[component]
fn CommandLine(row: Row, is_pocket: bool) -> Element {
    let bot = &row.listing.bot;
    let name = bot.display_name.as_ref().filter(|name| !name.is_empty());
    let mut written = format!("/{}", row.listing.command.name);
    for step in &row.path {
        written.push(' ');
        written.push_str(step);
    }
    rsx! {
        Avatar {
            picture: bot.avatar.clone(),
            name: name.unwrap_or(&bot.username).clone(),
            id: bot.id.to_string(),
            color: bot.avatar_color.clone(),
            size: if is_pocket { 28 } else { 24 },
        }
        div { class: "min-w-0 flex-1",
            div { class: "flex items-center gap-1.5",
                span { class: "{NAME} shrink-0", {written} }
                span { class: DETAIL, {row.description} }
            }
            div { class: "flex items-center gap-1.5 mt-0.5",
                span { class: "text-[11px] text-txt-tertiary truncate", "@{bot.username}" }
                BotBadge {}
            }
        }
    }
}

#[component]
fn StepLine(step: CommandOption) -> Element {
    let texts = use_texts();
    rsx! {
        span { class: "{NAME} shrink-0", {step.name} }
        span { class: "{DETAIL} flex-1 min-w-0", {step.description} }
        if step.kind == OptionKind::SubcommandGroup {
            span { class: "text-[11px] text-txt-tertiary shrink-0", {texts.get("chat:commands.group")} }
        }
    }
}

#[component]
fn OptionLine(option: CommandOption) -> Element {
    let texts = use_texts();
    rsx! {
        span { class: "{NAME} shrink-0", "{option.name}:" }
        span { class: "{DETAIL} flex-1 min-w-0", {option.description} }
        if option.required {
            span { class: "text-[11px] text-accent-primary shrink-0", {texts.get("chat:commands.required")} }
        }
        span { class: "text-[11px] text-txt-tertiary shrink-0", {option.kind.name()} }
    }
}

#[component]
fn ValueLine(value: Value) -> Element {
    rsx! {
        span { class: "{NAME} truncate", {value.label} }
        if let Some(detail) = value.detail {
            span { class: "{DETAIL} flex-1 min-w-0", {detail} }
        }
    }
}
