//! A space as others see it, and what of it can be changed on the spot.

use dioxus::prelude::*;

use super::form::Covered;
use crate::{
    parts::{
        Drawn, Icon, initial, picture_address,
        shapes::{CLOSE, PHOTO_CAMERA},
        space_gradient,
    },
    texts::use_texts,
};

/// How a space looks to whoever enters it.
#[component]
pub(crate) fn SpaceCard(
    /// Above everything: a colour, or a picture.
    strip: Element,
    picture: Element,
    name: String,
    /// The name is only an example.
    #[props(default)]
    is_example: bool,
    #[props(!optional)] about: Option<String>,
    /// Below the name.
    facts: Element,
    /// Below everything.
    #[props(default)]
    children: Option<Element>,
) -> Element {
    let color = if is_example {
        "text-txt-tertiary"
    } else {
        "text-txt-primary"
    };
    rsx! {
        div { class: "card overflow-hidden",
            {strip}
            div { class: "px-4 pb-4",
                div { class: "flex items-start gap-3",
                    div { class: "relative -mt-8 p-1 rounded-full bg-surface-card flex-shrink-0", {picture} }
                    div { class: "min-w-0 flex-1 pt-2",
                        div { class: "text-base font-semibold truncate {color}", {name} }
                        div { class: "flex items-center flex-wrap gap-x-3 gap-y-0.5 text-xs text-txt-tertiary",
                            {facts}
                        }
                    }
                }
                if let Some(about) = about.filter(|about| !about.trim().is_empty()) {
                    p { class: "text-[13px] text-txt-secondary mt-2 break-words line-clamp-3", {about} }
                }
                {children}
            }
        }
    }
}

/// The colours of a space at the top of its card.
#[component]
pub(crate) fn ColorStrip(
    /// What they follow from where none are chosen.
    #[props(default)]
    id: String,
    #[props(!optional)] color: Option<String>,
) -> Element {
    let ground = space_gradient(&id, color.as_deref()).css();
    rsx! {
        div { class: "h-14", style: "background:{ground}" }
    }
}

/// The wide picture of a space at the top of its card, or its colours. A click asks for another.
#[component]
pub(crate) fn BannerStrip(
    #[props(!optional)] picture: Option<String>,
    id: String,
    #[props(!optional)] color: Option<String>,
    is_busy: bool,
    is_off: bool,
    onpress: Callback<()>,
    onclear: Callback<()>,
) -> Element {
    let texts = use_texts();
    let ground = space_gradient(&id, color.as_deref()).css();
    let has_picture = picture.is_some();
    rsx! {
        div { class: "relative h-32",
            button {
                r#type: "button",
                class: "absolute inset-0 w-full h-full overflow-hidden group",
                class: if is_off { "cursor-default" },
                style: "background:{ground}",
                "aria-label": texts.get("spaces:settings.overview.uploadBanner"),
                disabled: is_off || is_busy,
                onclick: move |_| onpress.call(()),
                if let Some(picture) = picture {
                    img {
                        class: "w-full h-full object-cover",
                        src: picture_address(&picture),
                        alt: texts.get("spaces:settings.overview.bannerAlt"),
                    }
                }
                if !is_off {
                    span { class: "absolute right-3 bottom-3 h-8 px-2.5 rounded-lg bg-black/50 group-hover:bg-black/70 transition-colors text-white text-xs font-medium flex items-center gap-1.5",
                        Drawn { shape: PHOTO_CAMERA, size: 14 }
                        {texts.get("spaces:settings.overview.uploadBanner")}
                    }
                }
                if is_busy {
                    Covered {}
                }
            }
            if has_picture && !is_off {
                Clear {
                    name: texts.get("spaces:settings.overview.removeBanner"),
                    class: "right-3 top-3 w-8 h-8",
                    onpress: onclear,
                }
            }
        }
    }
}

/// The round picture of a space. A click asks for another.
#[component]
pub(crate) fn IconField(
    #[props(!optional)] picture: Option<String>,
    name: String,
    /// What the colours follow from where none are chosen.
    #[props(default)]
    id: String,
    #[props(!optional)] color: Option<String>,
    /// What the button is called.
    label: String,
    is_busy: bool,
    #[props(default)] is_off: bool,
    onpress: Callback<()>,
    onclear: Callback<()>,
) -> Element {
    let texts = use_texts();
    let ground = space_gradient(&id, color.as_deref()).css();
    let has_picture = picture.is_some();
    let remove = format!("{}: {label}", texts.get("common:actions.remove"));
    rsx! {
        button {
            r#type: "button",
            class: "relative w-16 h-16 rounded-full overflow-hidden flex items-center justify-center text-white block",
            class: if is_off { "cursor-default" } else { "hover:brightness-110 transition-[filter]" },
            style: "background:{ground}",
            "aria-label": label,
            disabled: is_off || is_busy,
            onclick: move |_| onpress.call(()),
            if let Some(picture) = picture {
                img {
                    class: "w-full h-full object-cover",
                    src: picture_address(&picture),
                    alt: "",
                }
            } else {
                span { class: "text-xl font-bold", {initial(&name)} }
            }
            if is_busy {
                Covered {}
            }
        }
        if !is_off {
            span { class: "absolute right-0 bottom-0 w-6 h-6 rounded-full bg-accent-primary text-white flex items-center justify-center pointer-events-none",
                Drawn { shape: PHOTO_CAMERA, size: 14 }
            }
        }
        if has_picture && !is_off {
            Clear { name: remove, class: "right-0 top-0 w-5 h-5", onpress: onclear }
        }
    }
}

/// Takes a picture away.
#[component]
fn Clear(name: String, class: &'static str, onpress: Callback<()>) -> Element {
    rsx! {
        button {
            r#type: "button",
            class: "absolute {class} rounded-full bg-black/60 hover:bg-accent-rose text-white flex items-center justify-center transition-colors touch-hit",
            title: name.clone(),
            "aria-label": name,
            onclick: move |_| onpress.call(()),
            Icon { shape: CLOSE, size: 12 }
        }
    }
}
