//! Draws the text of a message.

use dioxus::prelude::*;
use veyvox_client::invite_link;
use veyvox_domain::{ids::ConversationId, ids::UserId, mentions::RoleMention};

use super::code::Code;
use super::people::{Mentioned, Named, everyone, mentioned_person, mentioned_role};
use crate::{
    account::{use_api, use_view},
    app::use_is_light,
    host::use_host,
    parts::{readable, tint},
    people::Opener,
    text::markdown::{Block, Cell, Inline, Item, read},
    texts::use_texts,
    windows::{Window, use_windows},
};

/// Text with its formatting. Has to be in something that keeps line breaks.
#[component]
pub(crate) fn Rich(content: String, place: ConversationId) -> Element {
    let blocks = read(&content);
    rsx! {
        for (index , block) in blocks.iter().enumerate() {
            Fragment { key: "{index}",
                // The empty line between two paragraphs.
                if index > 0 {
                    div { class: "h-[1.5em]" }
                }
                {draw(block, place)}
            }
        }
    }
}

fn draw_all(blocks: &[Block], place: ConversationId) -> Element {
    rsx! {
        for (index , block) in blocks.iter().enumerate() {
            Fragment { key: "{index}", {draw(block, place)} }
        }
    }
}

fn draw(block: &Block, place: ConversationId) -> Element {
    match block {
        Block::Paragraph(line) => rsx! {
            span { class: "block", {draw_line(line, place)} }
        },
        Block::Heading(level, line) => {
            let class = match level {
                1 => "text-[1.5rem] font-bold text-txt-primary mt-2 mb-1",
                2 => "text-[1.25rem] font-bold text-txt-primary mt-2 mb-1",
                3 => "text-[1.1rem] font-bold text-txt-primary mt-1 mb-0.5",
                _ => "",
            };
            rsx! {
                div { class, {draw_line(line, place)} }
            }
        }
        Block::Quote(blocks) => rsx! {
            blockquote { class: "pl-3 border-l-[3px] border-interactive-muted my-0.5 whitespace-normal [&>span]:whitespace-pre-wrap",
                {draw_all(blocks, place)}
            }
        },
        Block::Code { language, text } => rsx! {
            Code { language: language.clone(), text: text.clone() }
        },
        Block::List {
            start: Some(start),
            items,
        } => rsx! {
            ol {
                class: "list-decimal pl-6 my-0.5 space-y-0.5 whitespace-normal",
                start: "{start}",
                {draw_items(items, place)}
            }
        },
        Block::List { start: None, items } => rsx! {
            ul { class: "list-disc pl-6 my-0.5 space-y-0.5 whitespace-normal", {draw_items(items, place)} }
        },
        Block::Table(rows) => {
            let (head, body): (Vec<_>, Vec<_>) = rows.iter().partition(|row| row.is_head);
            rsx! {
                div { class: "overflow-x-auto my-1",
                    table { class: "border-collapse text-[0.875rem]",
                        thead { class: "border-b border-border-soft",
                            for row in head {
                                tr { class: "border-b border-tint/[0.06]",
                                    for cell in &row.cells {
                                        th {
                                            class: "px-3 py-1.5 text-left text-txt-primary font-semibold",
                                            style: side(cell),
                                            {draw_line(&cell.content, place)}
                                        }
                                    }
                                }
                            }
                        }
                        tbody {
                            for row in body {
                                tr { class: "border-b border-tint/[0.06]",
                                    for cell in &row.cells {
                                        td { class: "px-3 py-1.5", style: side(cell), {draw_line(&cell.content, place)} }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        Block::Rule => rsx! {
            hr { class: "border-border-soft my-2" }
        },
    }
}

fn side(cell: &Cell) -> Option<String> {
    cell.align.map(|side| format!("text-align:{side}"))
}

fn draw_items(items: &[Item], place: ConversationId) -> Element {
    rsx! {
        for (index , item) in items.iter().enumerate() {
            li { key: "{index}", class: "[&>span]:whitespace-pre-wrap",
                if let Some(is_done) = item.is_done {
                    input { r#type: "checkbox", checked: is_done, disabled: true }
                    " "
                }
                for (index , block) in item.blocks.iter().enumerate() {
                    Fragment { key: "{index}",
                        match block {
                            Block::Paragraph(line) if item.is_tight => draw_line(line, place),
                            block => draw(block, place),
                        }
                    }
                }
            }
        }
    }
}

fn draw_line(line: &[Inline], place: ConversationId) -> Element {
    rsx! {
        for (index , inline) in line.iter().enumerate() {
            Fragment { key: "{index}", {draw_inline(inline, place)} }
        }
    }
}

fn draw_inline(inline: &Inline, place: ConversationId) -> Element {
    match inline {
        Inline::Text(text) => rsx! {
            {text.clone()}
        },
        Inline::Bold(line) => rsx! {
            strong { class: "font-bold text-txt-primary", {draw_line(line, place)} }
        },
        Inline::Italic(line) => rsx! {
            em { class: "italic", {draw_line(line, place)} }
        },
        Inline::Struck(line) => rsx! {
            del { class: "line-through text-txt-secondary", {draw_line(line, place)} }
        },
        Inline::Code(code) => rsx! {
            code { class: "px-[6px] py-px bg-surface-input border border-border-soft rounded text-[13.5px] font-mono text-accent-lavender",
                {code.clone()}
            }
        },
        Inline::Link { address, content } => rsx! {
            Link { address: address.clone(), {draw_line(content, place)} }
        },
        Inline::Picture {
            address,
            description,
        } => rsx! {
            div { class: "mt-1 max-w-[400px]",
                img {
                    src: "{address}",
                    alt: "{description}",
                    class: "max-w-full max-h-[300px] rounded-md",
                }
            }
        },
        Inline::Person(id) => rsx! {
            Person { place, id: *id }
        },
        Inline::Role(role) => rsx! {
            Role { place, role: *role }
        },
        Inline::Everyone(word) => rsx! {
            Badge { named: everyone(word.clone()) }
        },
    }
}

/// Leads out of the app, but for an invite of this server.
#[component]
pub(crate) fn Link(
    address: Option<String>,
    #[props(default = "text-txt-link hover:underline")] class: &'static str,
    children: Element,
) -> Element {
    let host = use_host();
    let api = use_api();
    let windows = use_windows();
    let title = address.clone();
    rsx! {
        a {
            role: "link",
            class: "cursor-pointer {class}",
            title,
            onclick: move |event| {
                event.stop_propagation();
                let Some(address) = &address else {
                    return;
                };
                let invite = api.peek().as_ref().and_then(|api| invite_link(address, api.origin()));
                match invite {
                    Some(code) => windows.open(Window::Invitation(code)),
                    None => host.open_link(address),
                }
            },
            {children}
        }
    }
}

/// A person who is mentioned.
#[component]
pub(crate) fn Person(
    place: ConversationId,
    id: ReadSignal<UserId>,
    /// It is in something that does something else when it is clicked.
    #[props(default)]
    is_still: bool,
) -> Element {
    let mentioned = use_view(move |world| mentioned_person(world, place, id()));
    let is_known = matches!(mentioned, Some(Mentioned::Known(_)));
    let mention = rsx! {
        Mention { mentioned, nobody: "chat:message.mention.unknownUser" }
    };
    if is_still || !is_known {
        return mention;
    }
    rsx! {
        Opener { user: Some(id()), place, class: "hover:underline", {mention} }
    }
}

/// A role that is mentioned.
#[component]
pub(crate) fn Role(place: ConversationId, role: ReadSignal<RoleMention>) -> Element {
    let texts = use_texts();
    let mentioned = use_view(move |world| {
        mentioned_role(
            world,
            place,
            role(),
            &texts.get("spaces:members.groups.owner"),
        )
    });
    rsx! {
        Mention { mentioned, nobody: "chat:message.mention.unknownRole" }
    }
}

#[component]
fn Mention(mentioned: Option<Mentioned>, nobody: &'static str) -> Element {
    let texts = use_texts();
    let named = match mentioned {
        None => return rsx! {},
        Some(Mentioned::Known(named)) => named,
        Some(Mentioned::Unknown(color)) => Named {
            name: texts.get(nobody),
            color: Some(color.to_owned()),
        },
    };
    rsx! {
        Badge { named }
    }
}

#[component]
pub(crate) fn Badge(named: Named) -> Element {
    let is_light = use_is_light();
    let color = named
        .color
        .map_or_default(|color| readable(&color, is_light()));
    rsx! {
        span {
            class: "inline-flex items-center rounded-[3px] px-[2px] font-medium",
            style: "color:{color};background-color:{tint(&color)}",
            "@{named.name}"
        }
    }
}
