//! What is above the first message of a conversation.

use dioxus::prelude::*;
use veyvox_client::api::Kind;
use veyvox_domain::ids::UserId;
use veyvox_locale::Piece;

use super::{use_part, use_talk};
use crate::{
    desk::use_desk,
    parts::{Avatar, AvatarStack, Face, Icon, shapes},
    people::{Opener, Question, use_people},
    texts::use_texts,
    windows::{GroupTab, Window, use_windows},
    wording::{conversation_name, others},
};

const PICTURE: u16 = 80;
const TITLE: &str = "text-[32px] leading-10 font-bold text-txt-primary";
const BUTTON: &str = "px-4 py-1.5 text-[14px] font-medium text-txt-primary rounded-[3px] bg-surface-elevated transition-colors touch:min-h-10";

#[derive(Debug, Clone, PartialEq)]
enum About {
    Partner {
        face: Option<Face>,
        /// Whether they are a friend.
        is_friend: bool,
    },
    Group {
        name: String,
        faces: Vec<Face>,
        picture: Option<String>,
        owner: String,
        owner_id: UserId,
    },
}

/// The start of a conversation.
#[component]
pub(super) fn Welcome() -> Element {
    let texts = use_texts();
    let talk = use_talk();
    if talk.rights.read().kind == Some(Kind::Channel) {
        return rsx! {
            div { class: "px-4 pt-8 pb-4",
                div { class: "w-[68px] h-[68px] rounded-full bg-surface-elevated flex items-center justify-center mb-4 text-txt-primary",
                    Icon { shape: shapes::CHANNEL, size: 42 }
                }
                h3 { class: TITLE, {texts.get("chat:list.welcome.channel.title")} }
                p { class: "text-txt-secondary text-[16px] mt-2",
                    {texts.get("chat:list.welcome.channel.description")}
                }
                div { class: "mt-6 border-b border-interactive-muted" }
            }
        };
    }
    rsx! {
        Direct {}
    }
}

#[component]
fn Direct() -> Element {
    let texts = use_texts();
    let about = use_part(move |world, place| {
        let conversation = world.conversation(place)?;
        let mut faces = Face::of(world, others(world, conversation));
        let Some(owner_id) = conversation.owner_id else {
            let face = (!faces.is_empty()).then(|| faces.swap_remove(0));
            let is_friend = face
                .as_ref()
                .is_some_and(|face| world.friends().any(|(friend, _)| friend.id == face.id));
            return Some(About::Partner { face, is_friend });
        };
        let owner = world.person(owner_id);
        Some(About::Group {
            name: conversation_name(world, conversation, texts),
            faces,
            picture: conversation.icon.clone(),
            owner: owner.map_or_else(
                || texts.get("common:states.unknown"),
                |owner| owner.shown_name().to_owned(),
            ),
            owner_id,
        })
    });
    match about.flatten() {
        None => rsx! {},
        Some(About::Partner { face, is_friend }) => rsx! {
            Partner { face, is_friend }
        },
        Some(About::Group {
            name,
            faces,
            picture,
            owner,
            owner_id,
        }) => rsx! {
            Group {
                name,
                faces,
                picture,
                owner,
                owner_id,
            }
        },
    }
}

#[component]
fn Partner(#[props(!optional)] face: Option<Face>, is_friend: bool) -> Element {
    let texts = use_texts();
    let desk = use_desk();
    let talk = use_talk();
    let friend: Option<UserId> = face.as_ref().filter(|_| is_friend).map(|face| face.id);
    let name = face.as_ref().map_or_default(|face| face.name.clone());
    let intro = texts.pieces("chat:list.welcome.dm.intro", &[("name", &name)]);
    rsx! {
        div { class: "px-4 pt-8 pb-4",
            div { class: "mb-2",
                if let Some(face) = &face {
                    Opener { user: Some(face.id), place: talk.place, class: "inline-block",
                        Avatar {
                            picture: face.picture.clone(),
                            name: face.name.clone(),
                            id: face.id.to_string(),
                            color: face.color.clone(),
                            size: PICTURE,
                        }
                    }
                }
            }
            h3 { class: TITLE,
                if face.is_some() {
                    {name}
                } else {
                    {texts.get("chat:list.welcome.dm.fallbackName")}
                }
            }
            p { class: "text-txt-secondary text-[14px] mt-1",
                for piece in intro {
                    match piece {
                        Piece::Text(text) => rsx! {
                            {text}
                        },
                        Piece::Tagged(_, text) => rsx! {
                            strong { {text} }
                        },
                        Piece::Break => rsx! {},
                    }
                }
            }
            if let Some(friend) = friend {
                div { class: "mt-4",
                    button {
                        r#type: "button",
                        class: BUTTON,
                        onclick: move |_| desk.request(move |api| async move { api.remove_friend(friend).await }),
                        {texts.get("chat:list.welcome.dm.removeFriend")}
                    }
                }
            }
            div { class: "mt-6 border-b border-interactive-muted" }
        }
    }
}

#[component]
fn Group(
    name: String,
    faces: Vec<Face>,
    #[props(!optional)] picture: Option<String>,
    owner: String,
    owner_id: UserId,
) -> Element {
    let texts = use_texts();
    let people = use_people();
    let talk = use_talk();
    let windows = use_windows();
    rsx! {
        div { class: "px-4 pt-8 pb-4",
            div { class: "mb-2", AvatarStack { faces, picture, size: PICTURE } }
            h3 { class: "{TITLE} mt-2", {name} }
            p { class: "text-txt-secondary text-[14px] mt-1", {texts.get("chat:list.welcome.group.intro")} }
            p { class: "text-xs text-txt-tertiary mt-1",
                for piece in texts.pieces("chat:list.welcome.group.owner", &[("name", &owner)]) {
                    match piece {
                        Piece::Text(text) => rsx! {
                            {text}
                        },
                        Piece::Tagged(_, text) => rsx! {
                            Opener {
                                user: Some(owner_id),
                                place: talk.place,
                                class: "font-bold text-txt-secondary hover:underline",
                                {text}
                            }
                        },
                        Piece::Break => rsx! {},
                    }
                }
            }
            div { class: "mt-4 flex items-center gap-2",
                button {
                    r#type: "button",
                    class: "px-4 py-1.5 bg-accent-primary hover:bg-accent-primary/80 text-white text-[14px] font-medium rounded-[3px] transition-colors touch:min-h-10",
                    onclick: move |_| windows.open(Window::GroupSettings(talk.place, GroupTab::Overview)),
                    {texts.get("chat:list.welcome.group.openSettings")}
                }
                button {
                    r#type: "button",
                    class: "{BUTTON} hover:bg-interactive-hover",
                    // Nobody comes back on their own, so this is asked, as everywhere else.
                    onclick: move |_| people.ask(Question::LeaveGroup(talk.place)),
                    {texts.get("chat:list.welcome.group.leave")}
                }
            }
            div { class: "mt-6 border-b border-interactive-muted" }
        }
    }
}
