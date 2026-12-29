use dioxus::prelude::*;
use veyvox_domain::stickers::{STICKER_NAME_MAX, sticker_name};

use crate::{layers::use_layers, stickers::NameField, texts::use_texts};

/// Asks for a name in one line.
#[component]
pub(crate) fn LineForm(
    class: &'static str,
    /// What gets the name, if there is a picture of it.
    #[props(default, into)]
    picture: Option<String>,
    first_name: String,
    label: String,
    /// What the button says.
    does: String,
    is_busy: bool,
    onsubmit: Callback<String>,
    onclose: Callback<()>,
) -> Element {
    let texts = use_texts();
    let layers = use_layers();
    use_drop(move || layers.give_focus_back());
    let mut name = use_signal(|| first_name);
    let can_submit = !is_busy && sticker_name(&name.read()).is_some();
    let submit = use_callback(move |()| {
        let wanted = sticker_name(&name.peek()).map(str::to_owned);
        if let Some(wanted) = wanted {
            onsubmit.call(wanted);
        }
    });
    rsx! {
        div { class,
            onkeydown: move |event| {
                // It is closed before the window around it.
                if event.key() == Key::Named(NamedKey::Escape) {
                    event.stop_propagation();
                    if !is_busy {
                        onclose.call(());
                    }
                }
            },
            if let Some(picture) = picture {
                img { src: picture, alt: "", class: "h-12 w-12 rounded object-contain" }
            }
            NameField {
                value: name(),
                most: STICKER_NAME_MAX,
                label,
                class: "input-standard min-w-48 flex-1",
                is_first: true,
                onchange: move |text| name.set(text),
                onenter: move |()| {
                    if can_submit {
                        submit.call(());
                    }
                },
            }
            button {
                r#type: "button",
                disabled: !can_submit,
                class: "sticker-primary-button",
                onclick: move |_| {
                    if can_submit {
                        submit.call(());
                    }
                },
                {does}
            }
            button {
                r#type: "button",
                disabled: is_busy,
                class: "sticker-secondary-button",
                onclick: move |_| {
                    if !is_busy {
                        onclose.call(());
                    }
                },
                {texts.get("chat:stickers.cancel")}
            }
        }
    }
}
