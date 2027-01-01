//! Who can find and enter a space.

use dioxus::prelude::*;
use veyvox_protocol::Visibility;

use crate::{
    parts::{Drawn, Group},
    pocket::shapes::INVITE,
    texts::use_texts,
};

/// How long the description of a space can be.
pub(in super::super) const DESCRIPTION_MOST: usize = 200;

/// All of them, the narrowest first.
const VISIBILITIES: [Visibility; 3] =
    [Visibility::Private, Visibility::Request, Visibility::Public];

/// The keys of what one is called and what it means.
struct Choice {
    label: &'static str,
    hint: &'static str,
}

/// As the server is told.
pub(in super::super) const fn word(visibility: Visibility) -> &'static str {
    match visibility {
        Visibility::Private => "private",
        Visibility::Request => "request",
        Visibility::Public => "public",
    }
}

const fn choice(visibility: Visibility) -> Choice {
    match visibility {
        Visibility::Private => Choice {
            label: "spaces:settings.access.visibility.options.private.label",
            hint: "spaces:settings.access.visibility.options.private.description",
        },
        Visibility::Request => Choice {
            label: "spaces:settings.access.visibility.options.request.label",
            hint: "spaces:settings.access.visibility.options.request.description",
        },
        Visibility::Public => Choice {
            label: "spaces:settings.access.visibility.options.public.label",
            hint: "spaces:settings.access.visibility.options.public.description",
        },
    }
}

/// The picture of who can enter.
const fn shape(visibility: Visibility) -> &'static str {
    const LOCK: &str = "M16.5 10.5V6.75a4.5 4.5 0 10-9 0v3.75m-.75 11.25h10.5a2.25 2.25 0 002.25-2.25v-6.75a2.25 2.25 0 00-2.25-2.25H6.75a2.25 2.25 0 00-2.25 2.25v6.75a2.25 2.25 0 002.25 2.25z";
    const WORLD: &str = "M12 21a9.004 9.004 0 008.716-6.747M12 21a9.004 9.004 0 01-8.716-6.747M12 21c2.485 0 4.5-4.03 4.5-9S14.485 3 12 3m0 18c-2.485 0-4.5-4.03-4.5-9S9.515 3 12 3m0 0a8.997 8.997 0 017.843 4.582M12 3a8.997 8.997 0 00-7.843 4.582m15.686 0A11.953 11.953 0 0112 10.5c-2.998 0-5.74-1.1-7.843-2.918m15.686 0A8.959 8.959 0 0121 12c0 .778-.099 1.533-.284 2.253m0 0A17.919 17.919 0 0112 16.5c-3.162 0-6.133-.815-8.716-2.247m0 0A9.015 9.015 0 013 12c0-1.605.42-3.113 1.157-4.418";
    match visibility {
        Visibility::Private => LOCK,
        Visibility::Request => INVITE,
        Visibility::Public => WORLD,
    }
}

/// Who can enter, in a few words.
#[component]
pub(in super::super) fn Who(visibility: Visibility) -> Element {
    let texts = use_texts();
    rsx! {
        span { class: "flex items-center gap-1",
            Drawn { shape: shape(visibility), size: 14, line: 1.6 }
            {texts.get(choice(visibility).label)}
        }
    }
}

/// Lets somebody choose who can enter.
#[component]
pub(in super::super) fn Visibilities(
    chosen: Visibility,
    onchoose: Callback<Visibility>,
) -> Element {
    let texts = use_texts();
    let title = texts.get("spaces:settings.access.visibility.label");
    rsx! {
        Group { title: title.clone(),
            div {
                role: "radiogroup",
                "aria-label": title,
                class: "grid grid-cols-3 gap-2",
                for own in VISIBILITIES {
                    button {
                        key: "{choice(own).label}",
                        r#type: "button",
                        role: "radio",
                        "aria-checked": "{chosen == own}",
                        class: "choice",
                        class: if chosen == own { "choice-on" } else { "choice-off" },
                        onclick: move |_| onchoose.call(own),
                        Drawn { shape: shape(own), size: 20, line: 1.6 }
                        {texts.get(choice(own).label)}
                    }
                }
            }
            p { "aria-live": "polite", class: "text-xs text-txt-tertiary mt-2.5", {texts.get(choice(chosen).hint)} }
        }
    }
}
