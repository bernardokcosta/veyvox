//! Finding a conversation, or somebody to begin one with.

use std::time::Duration;

use dioxus::prelude::*;
use veyvox_client::time::sleep;
use veyvox_client::world::World;
use veyvox_domain::ids::{ConversationId, UserId};
use veyvox_protocol::{Status, User};

use super::rail::Pictures;
use crate::{
    account::use_view,
    layers::{Align, At, Floating, Handle, Side, focus},
    parts::{Avatar, Face, Icon},
    people::{People, use_people},
    texts::{Texts, use_texts},
    wording::{conversation_name, others},
};

const MAGNIFIER: &str = "M15.5 14h-.79l-.28-.27A6.471 6.471 0 0016 9.5 6.5 6.5 0 109.5 16c1.61 0 3.09-.59 4.23-1.57l.27.28v.79l5 4.99L20.49 19l-4.99-5zm-6 0C7.01 14 5 11.99 5 9.5S7.01 5 9.5 5 14 7.01 14 9.5 11.99 14 9.5 14z";
/// More conversations than this are not offered.
const MOST: usize = 8;
/// Nobody is asked for before somebody stops writing for this long.
const PAUSE: Duration = Duration::from_millis(300);
/// The server finds nobody with less.
const SHORTEST: usize = 2;

/// A line of the list.
#[derive(Debug, Clone, PartialEq)]
enum Choice {
    Conversation(Talk),
    Person(Person),
}

#[derive(Debug, Clone, PartialEq)]
struct Talk {
    id: ConversationId,
    name: String,
    faces: Vec<Face>,
    icon: Option<String>,
    is_group: bool,
    status: Option<Status>,
    /// Who it is with, if it is one person.
    partner: Option<UserId>,
}

#[derive(Debug, Clone, PartialEq)]
struct Person {
    face: Face,
    name: String,
    /// What they sign in with, if they are called something else.
    username: Option<String>,
    status: Status,
}

impl From<&User> for Person {
    fn from(user: &User) -> Self {
        let name = user.shown_name().to_owned();
        Self {
            face: Face::from(user),
            username: (name != user.username).then(|| user.username.clone()),
            name,
            status: user.status,
        }
    }
}

/// Whether somebody is called what was written.
fn is_called(user: &User, wanted: &str) -> bool {
    [user.username.as_str(), user.shown_name()]
        .iter()
        .any(|name| name.to_lowercase().contains(wanted))
}

/// The friends who fit what was written. The server does not find those who hide their profile.
fn friends<'a>(all: impl Iterator<Item = &'a User>, written: &str) -> Vec<User> {
    let wanted = written.trim().to_lowercase();
    if wanted.is_empty() {
        return Vec::new();
    }
    all.filter(|user| is_called(user, &wanted))
        .take(MOST)
        .cloned()
        .collect()
}

/// The conversations that fit what was written: by their name, or by who is in them.
fn conversations(world: &World, written: &str, texts: Texts) -> Vec<Talk> {
    let wanted = written.trim().to_lowercase();
    let fits = |name: &str| name.to_lowercase().contains(&wanted);
    let all = world.conversations(None).into_iter();
    let fitting = all.filter_map(|conversation| {
        let others = others(world, conversation);
        let is_group = conversation.owner_id.is_some();
        if others.is_empty() && !is_group {
            return None;
        }
        let name = conversation_name(world, conversation, texts);
        let people = || others.iter().filter_map(|id| world.person(*id));
        let is_there = fits(&name) || people().any(|person| is_called(person, &wanted));
        let partner = people().next().filter(|_| !is_group);
        is_there.then(|| Talk {
            id: conversation.id,
            name,
            faces: Face::of(world, others.iter().copied()),
            icon: conversation.icon.clone(),
            is_group,
            status: partner.map(|partner| partner.status),
            partner: partner.map(|partner| partner.id),
        })
    });
    fitting.take(MOST).collect()
}

/// Conversations first, then the friends, then everybody else who was found.
fn choices(talks: Vec<Talk>, friends: &[User], found: &[User], me: Option<UserId>) -> Vec<Choice> {
    let with: Vec<UserId> = talks.iter().filter_map(|talk| talk.partner).collect();
    let is_friend = |id: UserId| friends.iter().any(|friend| friend.id == id);
    let strangers = found.iter().filter(|user| !is_friend(user.id));
    let others = friends
        .iter()
        .chain(strangers)
        .filter(|user| Some(user.id) != me && !with.contains(&user.id))
        .map(|user| Choice::Person(Person::from(user)));
    let talks = talks.into_iter().map(Choice::Conversation);
    talks.chain(others).collect()
}

/// The field above the list of conversations.
#[component]
pub(super) fn FindBar() -> Element {
    let texts = use_texts();
    let mut is_open = use_signal(|| false);
    rsx! {
        div { class: "flex-1 min-w-0",
            if is_open() {
                Field { onclose: move |()| is_open.set(false) }
            } else {
                button {
                    r#type: "button",
                    title: texts.get("dm:search.trigger"),
                    class: "w-full h-8 bg-surface-input text-txt-tertiary text-[13px] font-medium px-2 rounded-[4px] text-left border border-tint/[0.06] shadow-input hover:border-tint/[0.1] transition-colors truncate touch:h-10",
                    onclick: move |_| is_open.set(true),
                    {texts.get("dm:search.trigger")}
                }
            }
        }
    }
}

fn pick(people: &People, choice: &Choice) {
    match choice {
        Choice::Conversation(talk) => people.go_to(talk.id),
        Choice::Person(person) => people.write_to(person.face.id, || {}),
    }
}

#[component]
fn Field(onclose: Callback<()>) -> Element {
    let texts = use_texts();
    let people = use_people();
    let mut written = use_signal(String::new);
    let mut found = use_signal(Vec::<User>::new);
    let mut is_busy = use_signal(|| false);
    // An answer to anything but the last question is not shown.
    let mut turn = use_signal(|| 0_u32);
    let mut selected = use_signal(|| 0_usize);
    let mut bar = use_signal(|| None::<Handle>);
    // The list is as wide as the field.
    let mut width = use_signal(|| 0.0_f64);
    let known = use_view(move |world| {
        let me = world.me().id;
        choices(
            conversations(world, &written.read(), texts),
            &friends(world.friends().map(|(friend, _)| friend), &written.read()),
            &found.read(),
            Some(me),
        )
    });
    let choices = known.unwrap_or_default();
    let last = choices.len().saturating_sub(1);
    let chosen = selected().min(last);

    let write = move |text: String| {
        let asked = turn.peek().wrapping_add(1);
        turn.set(asked);
        let question = text.trim().to_owned();
        written.set(text);
        selected.set(0);
        found.set(Vec::new());
        let api = people.desk.account.peek().clone();
        let api = api.filter(|_| question.chars().count() >= SHORTEST);
        is_busy.set(api.is_some());
        let Some(api) = api else {
            return;
        };
        spawn(async move {
            sleep(PAUSE).await;
            if *turn.peek() != asked {
                return;
            }
            // Whoever is not found is not there: a failure says no more to somebody.
            let answer = api.find_people(&question).await.unwrap_or_default();
            if *turn.peek() == asked {
                found.set(answer);
                is_busy.set(false);
            }
        });
    };
    let on_key = {
        let choices = choices.clone();
        move |event: KeyboardEvent| match event.key() {
            Key::Named(NamedKey::Escape) => {
                event.prevent_default();
                event.stop_propagation();
                onclose.call(());
            }
            Key::Named(NamedKey::ArrowDown) => {
                event.prevent_default();
                selected.set((chosen + 1).min(last));
            }
            Key::Named(NamedKey::ArrowUp) => {
                event.prevent_default();
                selected.set(chosen.saturating_sub(1));
            }
            Key::Named(NamedKey::Enter) => {
                event.prevent_default();
                if let Some(choice) = choices.get(chosen) {
                    pick(&people, choice);
                    onclose.call(());
                }
            }
            _ => {}
        }
    };
    rsx! {
        div {
            class: "h-8 bg-surface-input rounded-[4px] flex items-center px-2 gap-1.5 border border-tint/[0.06] shadow-input",
            onmounted: move |event| bar.set(Some(Handle(event.data()))),
            onresize: move |event| {
                if let Ok(size) = event.get_border_box_size() {
                    width.set(size.width);
                }
            },
            Icon { shape: MAGNIFIER, size: 14, class: "text-txt-tertiary flex-shrink-0" }
            input {
                r#type: "text",
                class: "input-embedded flex-1 min-w-0 text-[13px] font-medium py-[5px]",
                placeholder: texts.get("dm:search.placeholder"),
                "aria-label": texts.get("dm:search.trigger"),
                value: "{written}",
                onmounted: move |event| focus(&event),
                oninput: move |event| {
                    let mut write = write;
                    write(event.value());
                },
                onkeydown: on_key,
            }
        }
        if let Some(at) = bar().filter(|_| width() > 0.0) {
            Floating {
                at: At::Element(at),
                side: Side::Below,
                align: Align::Start,
                gap: 4.0,
                ondismiss: onclose,
                Choices {
                    choices,
                    selected: chosen,
                    has_question: written.read().trim().chars().count() >= SHORTEST,
                    is_busy: is_busy(),
                    width: width(),
                    onpick: move |choice| {
                        pick(&people, &choice);
                        onclose.call(());
                    },
                }
            }
        }
    }
}

#[component]
fn Choices(
    choices: Vec<Choice>,
    selected: usize,
    has_question: bool,
    is_busy: bool,
    width: f64,
    onpick: Callback<Choice>,
) -> Element {
    let texts = use_texts();
    let heading =
        "px-3 pt-1.5 pb-1 text-[11px] font-bold text-txt-tertiary uppercase tracking-wider";
    let is_person = |choice: &Choice| matches!(choice, Choice::Person(_));
    let first_person = choices.iter().position(is_person);
    let is_empty = choices.is_empty();
    let note = "px-3 py-4 text-center text-txt-tertiary text-[13px]";
    rsx! {
        div {
            role: "listbox",
            "aria-label": texts.get("dm:search.trigger"),
            class: "glass rounded-lg shadow-xl max-h-[360px] overflow-y-auto scrollbar-thin py-1 animate-fade-in",
            style: "width:{width}px",
            for (index , choice) in choices.into_iter().enumerate() {
                Fragment { key: "{index}",
                    if first_person == Some(index) {
                        div { class: heading, {texts.get("dm:search.users")} }
                    } else if index == 0 && has_question {
                        div { class: heading, {texts.get("dm:search.conversations")} }
                    }
                    Line { choice, is_selected: index == selected, onpick }
                }
            }
            if is_busy && first_person.is_none() {
                div { class: heading, {texts.get("dm:search.users")} }
                div { class: "px-3 py-2 text-center text-txt-tertiary text-[13px]",
                    {texts.get("dm:search.searching")}
                }
            } else if is_empty {
                div { class: note,
                    {texts.get(if has_question { "dm:search.noResults" } else { "dm:search.emptyHint" })}
                }
            }
        }
    }
}

#[component]
fn Line(choice: Choice, is_selected: bool, onpick: Callback<Choice>) -> Element {
    let picked = choice.clone();
    rsx! {
        div {
            role: "option",
            "aria-selected": "{is_selected}",
            class: "flex items-center gap-2.5 px-2 py-1.5 mx-1 rounded cursor-pointer transition-colors",
            class: if is_selected { "bg-interactive-selected" } else { "hover:bg-interactive-hover" },
            onclick: move |_| onpick.call(picked.clone()),
            match choice {
                Choice::Conversation(talk) => rsx! {
                    Pictures {
                        faces: talk.faces,
                        is_group: talk.is_group,
                        icon: talk.icon,
                        size: 24,
                        status: talk.status,
                    }
                    span { class: "text-[14px] text-txt-primary truncate", {talk.name} }
                },
                Choice::Person(person) => rsx! {
                    Avatar {
                        picture: person.face.picture,
                        name: person.name.clone(),
                        id: person.face.id.to_string(),
                        color: person.face.color,
                        size: 24,
                        status: Some(person.status),
                    }
                    div { class: "flex-1 min-w-0 flex items-center gap-1.5",
                        span { class: "text-[14px] text-txt-primary truncate", {person.name} }
                        if let Some(username) = person.username {
                            span { class: "text-[12px] text-txt-tertiary truncate", "@{username}" }
                        }
                    }
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(id: u64, name: &str) -> User {
        serde_json::from_value(serde_json::json!({
            "id": id.to_string(), "username": name, "displayName": null, "avatar": null,
            "banner": null, "accentColor": null, "avatarColor": null, "bio": null,
            "status": "online", "customStatus": null, "isAdmin": false, "isBot": false,
            "discoverable": false, "profileUpdatedAt": 0, "createdAt": 0,
        }))
        .unwrap()
    }

    fn with(partner: Option<u64>) -> Talk {
        Talk {
            id: ConversationId::new(9),
            name: "bob".to_owned(),
            faces: Vec::new(),
            icon: None,
            is_group: partner.is_none(),
            status: None,
            partner: partner.map(UserId::new),
        }
    }

    fn names(choices: &[Choice]) -> Vec<&str> {
        let name = |choice: &'_ Choice| match choice {
            Choice::Conversation(_) => "a conversation",
            Choice::Person(person) => match person.name.as_str() {
                "bob" => "bob",
                _ => "somebody",
            },
        };
        choices.iter().map(name).collect()
    }

    #[test]
    fn whoever_one_talks_with_is_not_offered_again() {
        let found = [user(1, "alice"), user(2, "bob"), user(3, "carol")];
        let offered = choices(vec![with(Some(2))], &[], &found, Some(UserId::new(1)));
        assert_eq!(names(&offered), ["a conversation", "somebody"]);
    }

    #[test]
    fn a_friend_is_offered_once_also_if_the_server_does_not_find_them() {
        let all = [user(2, "bob"), user(3, "carol")];
        let found = friends(all.iter(), " BO ");
        assert_eq!(names(&choices(Vec::new(), &found, &[], None)), ["bob"]);
        assert_eq!(
            names(&choices(Vec::new(), &found, &all, None)),
            ["bob", "somebody"]
        );
        assert_eq!(friends(all.iter(), " "), []);
    }

    #[test]
    fn being_in_a_group_together_is_no_conversation_with_somebody() {
        let offered = choices(vec![with(None)], &[], &[user(2, "bob")], None);
        assert_eq!(names(&offered), ["a conversation", "bob"]);
    }
}
