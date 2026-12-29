use dioxus::prelude::*;
use veyvox_domain::stickers::STICKER_NAME_MAX;

use super::{Tray, Way, batch::Waiting, drop::Zone};
use crate::{
    parts::Drawn,
    stickers::{CROSS, NameField, PLUS, amount},
    texts::use_texts,
};

/// Several pictures in a list, each with its name.
#[component]
pub(super) fn Many(tray: Tray, waiting: Vec<Waiting>, onenter: Callback<()>) -> Element {
    let texts = use_texts();
    rsx! {
        div { class: "space-y-3",
            div { class: "flex items-center justify-between text-xs",
                span { class: "font-medium text-txt-secondary",
                    {texts.count("chat:stickers.selectedCount", amount(waiting.len()))}
                }
                button {
                    r#type: "button",
                    disabled: (tray.is_busy)(),
                    class: "text-xs text-accent-primary hover:underline font-medium touch:min-h-10",
                    onclick: move |_| tray.choose(Way::Append),
                    "+ "
                    {texts.get("chat:stickers.addMore")}
                }
            }
            div { class: "space-y-2 max-h-56 overflow-y-auto pr-1 scrollbar-thin",
                for (index , waiting) in waiting.into_iter().enumerate() {
                    Line { key: "{waiting.id}", tray, number: index + 1, waiting, onenter }
                }
            }
            Zone {
                tray,
                way: Way::Append,
                name: texts.get("chat:stickers.dropMore"),
                class: "flex w-full cursor-pointer items-center justify-center gap-1.5 rounded-lg border border-dashed py-2.5 text-xs text-txt-tertiary transition-colors hover:border-accent-primary/50 hover:text-txt-primary",
                active: "border-accent-primary bg-accent-primary/5 text-accent-primary",
                passive: "border-border-soft",
                Drawn { shape: PLUS, size: 14 }
                span { {texts.get("chat:stickers.dropMore")} }
            }
        }
    }
}

#[component]
fn Line(tray: Tray, number: usize, waiting: Waiting, onenter: Callback<()>) -> Element {
    let texts = use_texts();
    let is_busy = (tray.is_busy)();
    let Waiting {
        id,
        file,
        name,
        preview,
        problem,
    } = waiting;
    let shown_name = if name.is_empty() { &file.name } else { &name };
    let remove = texts.fill("chat:stickers.removeNamed", &[("name", shown_name)]);
    let label = texts.get("chat:stickers.name");
    rsx! {
        div { class: "flex items-center gap-2.5 rounded-lg border border-border-soft bg-surface-base/50 p-2",
            div { class: "flex h-12 w-12 shrink-0 items-center justify-center overflow-hidden rounded-md border border-border-soft bg-surface-elevated sticker-checkerboard",
                if let Some(preview) = preview {
                    img {
                        src: preview,
                        alt: texts.get("chat:stickers.preview"),
                        class: "h-full w-full object-contain",
                    }
                }
            }
            div { class: "min-w-0 flex-1",
                div { class: "mb-1 flex items-center justify-between gap-1 text-[11px] text-txt-tertiary",
                    span { class: "truncate", title: "{file.name}", {file.name.clone()} }
                    span { class: "shrink-0", {texts.bytes(file.size)} }
                }
                NameField {
                    value: name,
                    most: STICKER_NAME_MAX,
                    label: "{label} #{number}",
                    class: "input-search h-7 w-full text-xs px-2 py-1",
                    is_off: is_busy,
                    onchange: move |name| tray.rename(id, name),
                    onenter,
                }
                if let Some(problem) = problem {
                    p { class: "mt-1 text-[11px] leading-4 text-txt-danger", {problem} }
                }
            }
            button {
                r#type: "button",
                disabled: is_busy,
                "aria-label": remove,
                class: "sticker-icon-button shrink-0 text-txt-tertiary hover:text-txt-danger",
                onclick: move |_| {
                    if !is_busy {
                        tray.remove(id);
                    }
                },
                Drawn { shape: CROSS, size: 15, line: 1.8 }
            }
        }
    }
}
