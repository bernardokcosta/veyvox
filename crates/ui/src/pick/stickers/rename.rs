use dioxus::prelude::*;
use veyvox_domain::stickers::STICKER_NAME_MAX;
use veyvox_protocol::stickers::Sticker;

use crate::{
    account::use_api,
    stickers::{CloseButton, NameField, bad_name, large},
    texts::use_texts,
};

/// Calls an own sticker something else. It takes the place of the stickers: a window above
/// them would close the picker it belongs to.
#[component]
pub(super) fn Rename(
    sticker: ReadSignal<Sticker>,
    is_busy: Signal<bool>,
    onrename: Callback<Sticker>,
    onclose: Callback<()>,
) -> Element {
    let texts = use_texts();
    let api = use_api();
    let mut is_busy = is_busy;
    let mut name = use_signal(|| sticker.peek().name.clone());
    let mut problem = use_signal(String::new);
    let can_save = !is_busy() && !name.read().trim().is_empty();
    let save = use_callback(move |()| {
        if *is_busy.peek() || name.peek().trim().is_empty() {
            return;
        }
        if let Some(why) = bad_name(&name.peek(), texts) {
            problem.set(why);
            return;
        }
        let wanted = name.peek().trim().to_owned();
        if wanted == sticker.peek().name {
            onclose.call(());
            return;
        }
        let Some(api) = api.peek().clone() else {
            return;
        };
        is_busy.set(true);
        problem.set(String::new());
        let id = sticker.peek().id.clone();
        spawn(async move {
            let answer = api.rename_sticker(&id, &wanted).await;
            is_busy.set(false);
            match answer {
                Ok(sticker) => onrename.call(sticker),
                Err(failure) => problem.set(texts.failure(&failure)),
            }
        });
    });

    let shown = sticker.read();
    rsx! {
        div { class: "flex min-h-0 flex-1 flex-col",
            div { class: "flex items-center justify-between border-b border-border-soft px-4 py-3",
                h3 { class: "text-sm font-semibold", {texts.get("chat:stickers.renameTitle")} }
                CloseButton { name: texts.get("chat:stickers.cancel"), is_off: is_busy(), onclick: onclose }
            }
            div { class: "flex-1 min-h-0 overflow-y-auto scrollbar-thin p-4 space-y-3",
                div { class: "flex min-h-40 items-center justify-center rounded-xl border border-border-soft bg-surface-input/40 p-4 sticker-checkerboard",
                    img {
                        src: large(&shown.token),
                        alt: "{shown.name}",
                        class: "h-32 w-full object-contain",
                    }
                }
                div {
                    label { class: "mb-1.5 block text-xs font-medium text-txt-secondary",
                        {texts.get("chat:stickers.name")}
                    }
                    NameField {
                        value: name(),
                        most: STICKER_NAME_MAX,
                        label: texts.get("chat:stickers.name"),
                        class: "input-search w-full",
                        is_off: is_busy(),
                        is_first: true,
                        onchange: move |text| {
                            name.set(text);
                            problem.set(String::new());
                        },
                        onenter: save,
                    }
                }
                if !problem.read().is_empty() {
                    p {
                        role: "alert",
                        class: "rounded-lg bg-accent-rose/10 px-3 py-2 text-xs text-txt-danger",
                        "{problem}"
                    }
                }
            }
            div { class: "flex shrink-0 items-center justify-end gap-2 border-t border-border-soft px-4 py-3",
                button {
                    r#type: "button",
                    disabled: is_busy(),
                    class: "sticker-secondary-button",
                    onclick: move |_| {
                        if !is_busy() {
                            onclose.call(());
                        }
                    },
                    {texts.get("chat:stickers.cancel")}
                }
                button {
                    r#type: "button",
                    disabled: !can_save,
                    class: "sticker-primary-button",
                    onclick: move |_| save.call(()),
                    if is_busy() {
                        span { class: "sticker-spinner", "aria-hidden": "true" }
                    }
                    {texts.get("chat:stickers.rename")}
                }
            }
        }
    }
}
