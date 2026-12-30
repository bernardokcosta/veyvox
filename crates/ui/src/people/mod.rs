//! What can be done with people, from everywhere they are shown: their profile, the menu
//! of a member, and the questions that come before something is done.

mod activity;
mod app_icon;
mod card;
mod crown;
mod group;
mod mascot;
mod menu;
mod opener;
mod profile;
mod question;

use dioxus::prelude::*;
use veyvox_client::{
    api::{Answer, Api},
    world::{World, people::Friendship},
};
use veyvox_domain::ids::{ConversationId, ItemId, MessageId, SpaceId, UserId};
use veyvox_protocol::User;

use self::question::Asking;
pub(crate) use self::{
    activity::{ActivityLine, ProfileActivities, accent, is_rich, primary},
    card::Card,
    crown::Crown,
    group::{GroupMember, GroupRoster},
    mascot::{Mascot, Mood},
    menu::{member_items, plain},
    opener::Opener,
    profile::{Banner, Bio, Facts, Mutual, Nickname, Roles, use_facts, use_mutuals},
    question::Question,
};
use crate::{
    desk::{Desk, use_desk},
    layers::{At, Handle, Side},
    layout::{Layout, use_layout},
    measure,
    parts::{Toasts, Tone, use_toasts},
    place::{Place, use_place},
    texts::{Texts, use_texts},
    windows::{Window, Windows, use_windows},
};

/// The small profile that is open.
#[derive(Clone, PartialEq)]
struct Shown {
    user: UserId,
    /// Shows their roles there.
    space: Option<SpaceId>,
    at: At,
    side: Side,
}

/// Does things with people. Lives as long as somebody is signed in, so that a menu, a card
/// or a window can close before what it began ends.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct People {
    shown: Signal<Option<Shown>>,
    question: Signal<Option<Question>>,
    /// The message to go to, once its conversation is open.
    goal: Signal<Option<(ConversationId, MessageId)>>,
    /// The space to go to, once it is there.
    awaited: Signal<Option<SpaceId>>,
    layout: Layout,
    pub(crate) desk: Desk,
    pub(crate) place: Signal<Place>,
    pub(crate) windows: Windows,
    pub(crate) toasts: Toasts,
    pub(crate) texts: Texts,
}

/// Has to be called once, where [`Windows`] are known.
pub(crate) fn use_people_provider() {
    let desk = use_desk();
    let place = use_place();
    let windows = use_windows();
    let toasts = use_toasts();
    let texts = use_texts();
    let layout = use_layout();
    let people = use_context_provider(|| People {
        shown: Signal::new(None),
        question: Signal::new(None),
        goal: Signal::new(None),
        awaited: Signal::new(None),
        layout,
        desk,
        place,
        windows,
        toasts,
        texts,
    });
    use_effect(move || people.arrive());
}

pub(crate) fn use_people() -> People {
    use_context()
}

impl People {
    /// Shows the small profile of somebody next to where they are.
    pub(crate) fn show(mut self, user: UserId, space: Option<SpaceId>, at: At, side: Side) {
        self.shown.set(Some(Shown {
            user,
            space,
            at,
            side,
        }));
    }

    /// The same next to an element, also when that is gone soon. A row of a phone is as wide as
    /// the screen, and there is nothing next to it: that shows everything.
    pub(crate) fn show_next_to(
        self,
        user: UserId,
        space: Option<SpaceId>,
        element: Option<Handle>,
        side: Side,
    ) {
        if self.layout.is_pocket() {
            self.open_profile(user, space);
            return;
        }
        let Some(Handle(element)) = element else {
            return;
        };
        self.desk.spawn(async move {
            // Fails only if it is gone, and then there is nothing to be next to.
            if let Ok(around) = measure::around(&element).await {
                self.show(user, space, At::Place(around), side);
            }
        });
    }

    fn hide(mut self) {
        if self.shown.peek().is_some() {
            self.shown.set(None);
        }
    }

    /// Asks before something is done.
    pub(crate) fn ask(mut self, question: Question) {
        self.question.set(Some(question));
    }

    fn answered(mut self) {
        self.question.set(None);
    }

    /// Shows everything there is to know about somebody.
    pub(crate) fn open_profile(self, user: UserId, space: Option<SpaceId>) {
        self.windows.open(Window::Profile(user, space));
    }

    /// Opens a conversation that is known.
    pub(crate) fn go_to(self, id: ConversationId) {
        let mut place = self.place;
        place.set(Place::Home(Some(id)));
    }

    /// Opens a space. One that somebody just came into may not be there yet.
    pub(crate) fn go_to_space(mut self, id: SpaceId) {
        self.awaited.set(Some(id));
    }

    fn arrive(mut self) {
        let Some(id) = *self.awaited.read() else {
            return;
        };
        let is_there = |world: &World| world.space(id).is_some();
        if self.desk.known.read().as_ref().is_some_and(is_there) {
            self.awaited.set(None);
            self.place.set(Place::Space(id, None));
        }
    }

    /// Opens the conversation with somebody, and `then` does something else.
    pub(crate) fn write_to(self, user: UserId, then: impl FnOnce() + 'static) {
        let Some(api) = self.desk.account.peek().clone() else {
            return;
        };
        self.desk.spawn(async move {
            match api.open_conversation(user).await {
                Ok(conversation) => {
                    let id = conversation.id;
                    self.desk
                        .change(|world| world.conversation_opened(conversation));
                    self.go_to(id);
                    then();
                }
                Err(failure) => {
                    let reason = self.texts.failure(&failure);
                    let text = self
                        .texts
                        .fill("social:sendMessage.failed", &[("reason", &reason)]);
                    self.toasts.warn(text);
                }
            }
        });
    }

    /// Goes to a message, wherever that is.
    pub(crate) fn go_to_message(mut self, place: Place, message: MessageId) {
        if let Some(id) = place.conversation() {
            self.goal.set(Some((id, message)));
            let mut here = self.place;
            if *here.peek() != place {
                here.set(place);
            }
        }
    }

    /// The message that somebody wants to see in this conversation. Told only once.
    pub(crate) fn take_goal(mut self, place: ConversationId) -> Option<MessageId> {
        let (id, message) = (*self.goal.read())?;
        if id != place {
            return None;
        }
        self.goal.set(None);
        Some(message)
    }

    pub(crate) fn say_done(self, text: String) {
        self.toasts.show(Tone::Success, text);
    }
}

/// What can be done about being friends: the key of its name, and doing it. Asking for
/// friendship needs the name they sign in with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Step {
    Ask(String),
    Cancel(ItemId),
    Answer(ItemId, bool),
    Remove(UserId),
}

impl Step {
    /// The ones there are with somebody. Programs make no friends.
    pub(crate) fn with(friendship: Friendship, user: &User) -> Vec<Self> {
        match friendship {
            _ if user.is_bot || user.is_deleted => Vec::new(),
            Friendship::Myself => Vec::new(),
            Friendship::None => vec![Self::Ask(user.username.clone())],
            Friendship::Asked(id) => vec![Self::Cancel(id)],
            Friendship::Asks(id) => vec![Self::Answer(id, true), Self::Answer(id, false)],
            Friendship::Friends => vec![Self::Remove(user.id)],
        }
    }

    pub(crate) async fn take(self, api: Api) -> Answer<()> {
        match self {
            Self::Ask(name) => api.ask_friend(&name).await.map(|_| ()),
            Self::Cancel(id) => api.cancel_friend(id).await,
            Self::Answer(id, is_yes) => api.answer_friend(id, is_yes).await,
            Self::Remove(id) => api.remove_friend(id).await,
        }
    }
}

/// What somebody is called in a space.
pub(crate) fn member_name(world: &World, space: SpaceId, user: UserId) -> Option<String> {
    let member = world.space(space).and_then(|it| it.members.get(&user));
    let nickname = member.and_then(|member| member.nickname.clone());
    let name = || world.person(user).map(|user| user.shown_name().to_owned());
    nickname.filter(|name| !name.is_empty()).or_else(name)
}

/// Where the small profile and the questions are. Once, for whoever is signed in.
#[component]
pub(crate) fn PeopleLayer() -> Element {
    let people = use_people();
    let shown = people.shown.read().clone();
    let question = *people.question.read();
    rsx! {
        if let Some(Shown { user, space, at, side }) = shown {
            // A key counts only in a list: somebody else is another card.
            for user in [user] {
                Card { key: "{user}", user, space, at: at.clone(), side, onclose: move |()| people.hide() }
            }
        }
        if let Some(question) = question {
            Asking { question }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(is_bot: bool) -> User {
        serde_json::from_value(serde_json::json!({
            "id": "2", "username": "bob", "displayName": null, "avatar": null,
            "banner": null, "accentColor": null, "avatarColor": null, "bio": null,
            "status": "online", "customStatus": null, "isAdmin": false, "isBot": is_bot,
            "discoverable": false, "profileUpdatedAt": 0, "createdAt": 0,
        }))
        .unwrap()
    }

    #[test]
    fn the_next_step_follows_from_what_two_people_are() {
        let id = ItemId::new(7);
        assert_eq!(
            Step::with(Friendship::None, &user(false)),
            [Step::Ask("bob".to_owned())]
        );
        assert_eq!(
            Step::with(Friendship::Asks(id), &user(false)),
            [Step::Answer(id, true), Step::Answer(id, false)]
        );
        assert_eq!(Step::with(Friendship::Myself, &user(false)), []);
    }

    #[test]
    fn a_program_is_nobodys_friend() {
        assert_eq!(Step::with(Friendship::None, &user(true)), []);
    }
}
