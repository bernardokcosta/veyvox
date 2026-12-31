//! Who somebody is, and the way to everything that is about them.

use dioxus::prelude::*;
use veyvox_protocol::User;

use super::{Step, row::Row, shapes, use_pocket};
use crate::{
    account::use_view,
    desk::use_desk,
    frame::friends::use_asking,
    layers::Confirm,
    parts::{Avatar, Drawn, picture_address},
    text::emoji::with_emojis,
    texts::use_texts,
    updates::use_updates,
    windows::SettingsTab,
};

/// Behind somebody who chose neither a picture nor a colour.
const USUAL: &str =
    "linear-gradient(135deg, rgb(var(--accent-primary)), rgb(var(--accent-lavender)))";
const CARD: &str = "mt-4 mx-4 flex-shrink-0 rounded-xl bg-surface-channel overflow-hidden";

const ROWS: [(&str, &str, Step); 4] = [
    (
        shapes::EDIT,
        "mobile:you.editProfile",
        Step::Setting(SettingsTab::Account),
    ),
    (shapes::PEOPLE, "common:labels.friends", Step::Friends),
    (shapes::BOOKMARK, "bookmarks:title", Step::Bookmarks),
    (
        shapes::VOICE,
        "settings:nav.tabs.voice",
        Step::Setting(SettingsTab::Voice),
    ),
];

#[component]
pub(super) fn YouScreen() -> Element {
    let texts = use_texts();
    let pocket = use_pocket();
    let desk = use_desk();
    let has_news = use_updates().has_news();
    let asking = use_asking();
    let mut is_leaving = use_signal(|| false);
    let Some(me) = use_view(|world| world.me().clone()) else {
        return rsx! {};
    };
    let settings = if has_news {
        "admin:updates.badge.settingsAriaLabel"
    } else {
        "common:labels.settings"
    };
    rsx! {
        div { class: "flex flex-col h-full bg-surface-base overflow-y-auto",
            header { class: "h-12 flex items-center justify-end px-3 flex-shrink-0",
                button {
                    r#type: "button",
                    class: "w-8 h-8 touch:w-10 touch:h-10 flex items-center justify-center text-txt-secondary hover:text-txt-primary relative",
                    "aria-label": texts.get(settings),
                    onclick: move |_| pocket.open(Step::Settings),
                    Drawn { shape: shapes::GEAR, size: 20, line: 1.5 }
                    if has_news {
                        span { class: "absolute top-0.5 right-0.5 w-1.5 h-1.5 rounded-full bg-accent-amber" }
                    }
                }
            }
            Card { me }
            div { class: CARD,
                for (index , (shape , label , step)) in ROWS.into_iter().enumerate() {
                    div {
                        key: "{label}",
                        class: if index > 0 { "border-t border-border-soft" },
                        Row {
                            shape,
                            label: texts.get(label),
                            waiting: if step == Step::Friends { asking } else { 0 },
                            onopen: move |()| pocket.open(step),
                        }
                    }
                }
            }
            div { class: "{CARD} mb-8",
                button {
                    r#type: "button",
                    class: "w-full flex items-center gap-3 px-4 py-3.5 hover:bg-interactive-hover text-left transition-colors text-accent-rose",
                    onclick: move |_| is_leaving.set(true),
                    Drawn { shape: shapes::SIGN_OUT, size: 20, line: 1.5 }
                    span { class: "text-sm flex-1", {texts.get("settings:nav.logOut")} }
                }
            }
        }
        if is_leaving() {
            Confirm {
                title: texts.get("settings:nav.logOut"),
                label: texts.get("settings:nav.logOut"),
                onconfirm: move |()| {
                    is_leaving.set(false);
                    desk.sign_out();
                },
                onclose: move |()| is_leaving.set(false),
                {texts.get("mobile:you.logOutConfirm")}
            }
        }
    }
}

/// How others see them.
#[component]
fn Card(me: User) -> Element {
    let name = me.shown_name().to_owned();
    let custom_status = me.custom_status.filter(|text| !text.is_empty());
    let bio = me.bio.filter(|bio| !bio.is_empty());
    let behind = me.accent_color.as_deref().unwrap_or(USUAL);
    rsx! {
        div { class: "mx-4 flex-shrink-0 rounded-xl overflow-hidden bg-surface-channel",
            if let Some(banner) = &me.banner {
                img {
                    class: "h-24 w-full object-cover block",
                    src: picture_address(banner),
                    alt: "",
                }
            } else {
                div { class: "h-24", style: "background:{behind}" }
            }
            div { class: "px-4 -mt-10 relative z-10",
                div { class: "w-20 h-20 rounded-full border-4 border-surface-channel overflow-hidden",
                    Avatar {
                        picture: me.avatar,
                        name: name.clone(),
                        id: me.id.to_string(),
                        color: me.avatar_color,
                        size: 72,
                    }
                }
            }
            div { class: "px-4 pb-4 pt-2",
                h2 { class: "text-lg font-bold text-txt-primary", {name} }
                p { class: "text-sm text-txt-secondary", dir: "ltr", "@{me.username}" }
                if let Some(custom_status) = custom_status {
                    p { class: "text-sm text-txt-secondary mt-1", {with_emojis(&custom_status).into_owned()} }
                }
                if let Some(bio) = bio {
                    p { class: "text-sm text-txt-message mt-2 whitespace-pre-wrap",
                        {with_emojis(&bio).into_owned()}
                    }
                }
            }
        }
    }
}
