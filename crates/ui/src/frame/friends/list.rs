//! The friends, and what can be done with one of them.

use dioxus::prelude::*;
use veyvox_client::world::World;
use veyvox_domain::ids::UserId;
use veyvox_protocol::Status;

use super::{
    ADD, CROSS, MESSAGE, PERSON,
    parts::{Nothing, Person, Section, Shown, use_shown},
};
use crate::{
    account::use_view,
    calls::use_phone,
    frame::{direct::call_somebody, main::PHONE},
    layers::{Item, action, use_menu},
    layout::use_layout,
    parts::{Icon, shapes, status_text},
    people::{ActivityLine, Mood, Question, use_people},
    texts::use_texts,
    windows::Window,
};

const MORE: &str = "M6 10c-1.1 0-2 .9-2 2s.9 2 2 2 2-.9 2-2-.9-2-2-2zm12 0c-1.1 0-2 .9-2 2s.9 2 2 2 2-.9 2-2-.9-2-2-2zm-6 0c-1.1 0-2 .9-2 2s.9 2 2 2 2-.9 2-2-.9-2-2-2z";

/// A friend, with what the list is ordered and searched by.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Listed {
    id: UserId,
    /// In small letters, as the name to sign in with is.
    name: String,
    username: String,
    is_there: bool,
}

impl Listed {
    fn is_called(&self, name: &str) -> bool {
        self.name.contains(name) || self.username.contains(name)
    }
}

/// All friends, by their names.
fn listed(world: &World) -> Vec<Listed> {
    let friends = world.friends().map(|(friend, _)| Listed {
        id: friend.id,
        name: friend.shown_name().to_lowercase(),
        username: friend.username.to_lowercase(),
        is_there: friend.status != Status::Offline,
    });
    let mut friends: Vec<_> = friends.collect();
    friends.sort_by(|one, other| (&one.name, one.id).cmp(&(&other.name, other.id)));
    friends
}

/// Those who have `query` in one of their names: who is there, and who is not.
fn found(friends: &[Listed], query: &str) -> (Vec<UserId>, Vec<UserId>) {
    let query = query.trim().trim_start_matches('@').to_lowercase();
    let (online, offline): (Vec<&Listed>, Vec<&Listed>) = friends
        .iter()
        .filter(|friend| friend.is_called(&query))
        .partition(|friend| friend.is_there);
    let ids = |friends: Vec<&Listed>| friends.into_iter().map(|friend| friend.id).collect();
    (ids(online), ids(offline))
}

/// How many are there, and how many friends there are.
pub(super) fn count(world: &World) -> (usize, usize) {
    world.friends().fold((0, 0), |(online, all), (friend, _)| {
        (
            online + usize::from(friend.status != Status::Offline),
            all + 1,
        )
    })
}

/// The friends, all of them or only who `is_online`.
#[component]
pub(super) fn Friends(
    is_online: ReadSignal<bool>,
    onall: Callback<()>,
    onadd: Callback<()>,
) -> Element {
    let texts = use_texts();
    let friends = use_view(listed).unwrap_or_default();
    let mut query = use_signal(String::new);
    if friends.is_empty() {
        return rsx! {
            Nothing { mood: Mood::Lonely, text: texts.get("social:empty.all"),
                button {
                    r#type: "button",
                    class: "btn btn-primary",
                    onclick: move |_| onadd.call(()),
                    Icon { shape: ADD, size: 18 }
                    {texts.get("social:tabs.add")}
                }
            }
        };
    }

    let is_pocket = use_layout().is_pocket();
    let (online, offline) = if is_pocket {
        found(&friends, &query.read())
    } else {
        found(&friends, "")
    };
    let offline = if is_online() { Vec::new() } else { offline };
    let is_empty = online.is_empty() && offline.is_empty();
    let is_search = !query.read().trim().is_empty();
    let sections = [
        ("social:sections.online", online),
        ("social:sections.offline", offline),
    ];
    rsx! {
        // Elsewhere the field above the conversations finds them.
        if is_pocket {
            Search {
                query: query(),
                placeholder: texts.get("dm:addMember.searchPlaceholder"),
                onchange: move |text| query.set(text),
            }
        }
        if is_empty && is_search {
            Nothing { mood: Mood::Idle, text: texts.get("dm:addMember.noMatch") }
        } else if is_empty {
            Nothing { mood: Mood::Idle, text: texts.get("social:empty.online"),
                button {
                    r#type: "button",
                    class: "btn btn-quiet",
                    onclick: move |_| onall.call(()),
                    {texts.fill("social:sections.all", &[("n", &friends.len())])}
                }
            }
        }
        for (title , friends) in sections.into_iter().filter(|(_, friends)| !friends.is_empty()) {
            Section { key: "{title}", title: (!is_online()).then(|| texts.fill(title, &[("n", &friends.len())])),
                for id in friends {
                    Friend { key: "{id}", id }
                }
            }
        }
    }
}

/// A field to look for somebody.
#[component]
pub(super) fn Search(
    #[props(default = shapes::SEARCH)] shape: &'static str,
    query: String,
    placeholder: String,
    onchange: Callback<String>,
) -> Element {
    let texts = use_texts();
    let is_empty = query.is_empty();
    rsx! {
        div { class: "relative",
            input {
                r#type: "text",
                class: "input-search block w-full pl-9 pr-10",
                placeholder: placeholder.clone(),
                "aria-label": placeholder,
                value: query,
                oninput: move |event| onchange.call(event.value()),
            }
            div { class: "absolute inset-y-0 left-3 flex items-center text-txt-tertiary pointer-events-none",
                Icon { shape, size: 16 }
            }
            if !is_empty {
                button {
                    r#type: "button",
                    class: "btn-icon absolute right-1 top-1/2 -translate-y-1/2 text-txt-tertiary hover:text-txt-primary",
                    title: texts.get("common:actions.clear"),
                    onclick: move |_| onchange.call(String::new()),
                    Icon { shape: shapes::CLOSE, size: 14 }
                }
            }
        }
    }
}

/// What somebody is doing, or that they are there.
#[component]
fn Doing(shown: Shown) -> Element {
    let texts = use_texts();
    let is_there = shown.status != Status::Offline;
    let says_something =
        shown.own_status.is_some() || shown.activities.iter().any(|it| !it.name.is_empty());
    rsx! {
        if is_there && says_something {
            ActivityLine { activities: shown.activities, status: shown.own_status }
        } else {
            div { class: "text-xs text-txt-tertiary truncate", {texts.get(status_text(shown.status))} }
        }
    }
}

#[component]
fn Friend(id: UserId) -> Element {
    const BUTTON: &str = "btn-icon text-txt-tertiary hover:text-txt-primary hover:bg-tint/[0.08]";
    let texts = use_texts();
    let people = use_people();
    let phone = use_phone();
    let menu = use_menu();
    let Some(shown) = use_shown(id) else {
        return rsx! {};
    };
    let is_pocket = use_layout().is_pocket();
    let write = move || people.write_to(id, || {});
    let items = move || -> Vec<Item> {
        vec![
            action(texts.get("dm:memberRow.viewProfile"), PERSON, move || {
                people.open_profile(id, None);
            }),
            action(texts.get("social:friend.message"), MESSAGE, write),
            action(
                texts.get("spaces:main.dm.startVoiceCall"),
                PHONE,
                move || {
                    call_somebody(&people, &phone, id, false);
                },
            ),
            action(
                texts.get("spaces:main.dm.startVideoCall"),
                shapes::CAMERA,
                move || call_somebody(&people, &phone, id, true),
            ),
            action(
                texts.get("spaces:inviteFriend.contextMenu"),
                shapes::ADD_PEOPLE,
                move || people.windows.open(Window::InviteFriend(id)),
            ),
            Item::Line,
            action(texts.get("social:friend.remove"), CROSS, move || {
                people.ask(Question::Unfriend(id));
            })
            .danger(),
        ]
    };
    let is_away = shown.status == Status::Offline;
    rsx! {
        div {
            class: "flex items-center gap-3 px-2.5 py-2 min-h-[60px] rounded-lg cursor-pointer hover:bg-tint/[0.05] transition-colors",
            onclick: move |_| write(),
            oncontextmenu: move |event| menu.open(&event, items()),
            Person {
                id,
                has_username: !is_pocket,
                shown: shown.clone(),
                line: rsx! {
                    div { class: if is_away { "opacity-80" },
                        Doing { shown }
                    }
                },
                button {
                        r#type: "button",
                        title: texts.get("social:friend.message"),
                        class: BUTTON,
                        onclick: move |event| {
                            event.stop_propagation();
                            write();
                        },
                        Icon { shape: MESSAGE, size: 18 }
                    }
                if !is_pocket {
                    button {
                        r#type: "button",
                        title: texts.get("spaces:main.dm.startVoiceCall"),
                        class: BUTTON,
                        onclick: move |event| {
                            event.stop_propagation();
                            call_somebody(&people, &phone, id, false);
                        },
                        Icon { shape: PHONE, size: 18 }
                    }
                }
                button {
                    r#type: "button",
                    title: texts.get("chat:preview.more"),
                    class: BUTTON,
                    onclick: move |event| menu.open(&event, items()),
                    Icon { shape: MORE, size: 20 }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn friend(id: u64, name: &str, username: &str, is_there: bool) -> Listed {
        Listed {
            id: UserId::new(id),
            name: name.to_lowercase(),
            username: username.to_owned(),
            is_there,
        }
    }

    #[rstest]
    #[case::nothing("", &[1, 3], &[2])]
    #[case::a_part_of_a_name("ob", &[1], &[])]
    #[case::large_letters("CAROL", &[], &[2])]
    #[case::the_name_to_sign_in_with("@dav", &[3], &[])]
    #[case::spaces_around(" bob ", &[1], &[])]
    #[case::nobody("zed", &[], &[])]
    fn a_friend_is_found_by_either_name(
        #[case] query: &str,
        #[case] online: &[u64],
        #[case] offline: &[u64],
    ) {
        let friends = [
            friend(1, "Bob", "robert", true),
            friend(2, "Carol", "carol", false),
            friend(3, "Dee", "dave", true),
        ];
        let ids = |ids: &[u64]| ids.iter().copied().map(UserId::new).collect::<Vec<_>>();
        assert_eq!(found(&friends, query), (ids(online), ids(offline)));
    }
}
