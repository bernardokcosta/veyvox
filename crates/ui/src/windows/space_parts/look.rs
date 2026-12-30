//! How a space looks: its picture and its colours.

use dioxus::prelude::*;

use super::form::Covered;
use crate::{
    parts::{Drawn, initial, picture_address, space_gradient},
    texts::use_texts,
};

/// The colours to choose from, by the names the server keeps.
pub(crate) const COLORS: [&str; 7] = ["mint", "sky", "lavender", "coral", "rose", "teal", "amber"];

const PHOTO: &str = "M3 9a2 2 0 012-2h.93a2 2 0 001.664-.89l.812-1.22A2 2 0 0110.07 4h3.86a2 2 0 011.664.89l.812 1.22A2 2 0 0018.07 7H19a2 2 0 012 2v9a2 2 0 01-2 2H5a2 2 0 01-2-2V9zM15 13a3 3 0 11-6 0 3 3 0 016 0z";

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

/// Says that a picture can be changed, while the mouse is on it.
#[component]
pub(crate) fn Changeable() -> Element {
    rsx! {
        div { class: "absolute inset-0 bg-black/50 opacity-0 group-hover:opacity-100 transition-opacity flex items-center justify-center",
            Drawn { shape: PHOTO, size: 20, class: "text-white" }
        }
    }
}

/// The picture of a space, as a button that asks for another one.
#[component]
pub(crate) fn SpacePicture(
    #[props(!optional)] picture: Option<String>,
    name: String,
    /// What the colours follow from where none are chosen.
    #[props(default)]
    id: String,
    #[props(!optional)] color: Option<String>,
    size: u16,
    /// Below the letter.
    #[props(default)]
    hint: Option<String>,
    is_busy: bool,
    #[props(default)] is_off: bool,
    onpress: Callback<()>,
) -> Element {
    let gradient = space_gradient(&id, color.as_deref()).css();
    // With a hint its colours reach below the edge, and what lies on them is a bit softer.
    let is_whole = hint.is_some() && picture.is_none();
    let ground = if is_whole {
        format!("background:{gradient};")
    } else {
        String::new()
    };
    let letter = (size * 3).div_ceil(10);
    rsx! {
        button {
            r#type: "button",
            class: "relative rounded-full border-2 border-dashed border-border-soft transition-colors flex items-center justify-center overflow-hidden flex-shrink-0 group",
            class: if is_off { "cursor-default" } else { "hover:border-accent-primary cursor-pointer" },
            class: if !is_whole { "bg-surface-input" },
            style: "{ground}width:{size}px;height:{size}px",
            disabled: is_off || is_busy,
            onclick: move |_| onpress.call(()),
            if let Some(picture) = picture {
                img {
                    class: "w-full h-full object-cover",
                    src: picture_address(&picture),
                    alt: name,
                }
                if !is_off {
                    Changeable {}
                }
            } else {
                div {
                    class: "w-full h-full rounded-full flex flex-col items-center justify-center gap-1",
                    class: if is_whole { "text-white/90 group-hover:text-white transition-colors" } else { "text-white" },
                    style: (!is_whole).then(|| format!("background:{gradient}")),
                    span {
                        class: "font-bold",
                        style: "font-size:{letter}px;line-height:{letter + 8}px",
                        {initial(&name)}
                    }
                    if let Some(hint) = hint {
                        span { class: "text-[9px] font-medium opacity-60", {hint} }
                    }
                }
            }
            if is_busy {
                Covered {}
            }
        }
    }
}

/// A wide picture, as a button that asks for another one.
#[component]
pub(crate) fn Banner(
    #[props(!optional)] picture: Option<String>,
    name: String,
    is_busy: bool,
    is_off: bool,
    onpress: Callback<()>,
) -> Element {
    const PICTURE: &str = "M2.25 15.75l5.159-5.159a2.25 2.25 0 013.182 0l5.159 5.159m-1.5-1.5l1.409-1.409a2.25 2.25 0 013.182 0l2.909 2.909M3.75 21h16.5A2.25 2.25 0 0022.5 18.75V5.25A2.25 2.25 0 0020.25 3H3.75A2.25 2.25 0 001.5 5.25v13.5A2.25 2.25 0 003.75 21z";
    let texts = use_texts();
    rsx! {
        button {
            r#type: "button",
            class: "relative w-full h-24 rounded-lg bg-surface-input border-2 border-dashed border-border-soft flex items-center justify-center overflow-hidden group transition-colors",
            class: if is_off { "cursor-default" } else { "hover:border-accent-primary cursor-pointer" },
            disabled: is_off || is_busy,
            onclick: move |_| onpress.call(()),
            if let Some(picture) = picture {
                img {
                    class: "w-full h-full object-cover",
                    src: picture_address(&picture),
                    alt: name,
                }
                if !is_off {
                    Changeable {}
                }
            } else {
                div { class: "flex flex-col items-center gap-1 text-txt-tertiary",
                    Drawn { shape: PICTURE, line: 1.5, class: "opacity-40" }
                    span { class: "text-[11px]", {texts.get("spaces:settings.overview.uploadBanner")} }
                }
            }
            if is_busy {
                Covered {}
            }
        }
    }
}
