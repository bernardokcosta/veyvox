//! The colours of a space.

use dioxus::prelude::*;

use crate::{parts::space_gradient, texts::use_texts};

/// The colours to choose from, by the names the server keeps.
pub(crate) const COLORS: [&str; 7] = ["mint", "sky", "lavender", "coral", "rose", "teal", "amber"];

/// One of the colours.
#[component]
pub(crate) fn Colors(
    #[props(!optional)] chosen: Option<String>,
    #[props(default)] is_off: bool,
    #[props(default)] class: String,
    onchoose: Callback<&'static str>,
) -> Element {
    let texts = use_texts();
    rsx! {
        div { class: "flex gap-2 {class}",
            for name in COLORS {
                {
                    let gradient = space_gradient("", Some(name));
                    let is_chosen = chosen.as_deref() == Some(name);
                    let (border, shadow) = if is_chosen {
                        ("white", format!("0 0 0 2px {}40", gradient.glow))
                    } else {
                        ("transparent", "none".to_owned())
                    };
                    rsx! {
                        button {
                            key: "{name}",
                            r#type: "button",
                            class: "w-7 h-7 rounded-full border-2 transition-all hover:scale-110 disabled:cursor-default touch:w-9 touch:h-9",
                            style: "background:{gradient.css()};border-color:{border};box-shadow:{shadow}",
                            title: texts.get(&format!("common:colors.{name}")),
                            disabled: is_off,
                            onclick: move |_| onchoose.call(name),
                        }
                    }
                }
            }
        }
    }
}
