//! The menu of somebody in a space.

use std::{cell::Cell, rc::Rc};

use dioxus::prelude::*;
use veyvox_client::world::World;
use veyvox_domain::ids::{RoleId, SpaceId, UserId};
use veyvox_protocol::Role;

use super::{People, Question, Step};
use crate::layers::Item;

/// Something that can be done, without a picture.
pub(crate) fn plain(label: String, act: impl Fn() + 'static) -> Item {
    Item::Action {
        label,
        icon: None,
        is_crossed: false,
        is_danger: false,
        is_off: false,
        question: None,
        act: Rc::new(act),
    }
}

impl Step {
    /// The key of what a menu calls it.
    pub(crate) const fn label(&self) -> &'static str {
        match self {
            Self::Ask(_) => "social:profile.addFriend",
            Self::Cancel(_) => "social:request.cancel",
            Self::Answer(_, true) => "common:actions.accept",
            Self::Answer(_, false) => "common:actions.decline",
            Self::Remove(_) => "social:friend.remove",
        }
    }
}

/// The roles one can give or take, highest first. That of a bot stays with it.
fn roles_to_give(world: &World, space: SpaceId) -> Vec<&Role> {
    let Some(space) = world.space(space) else {
        return Vec::new();
    };
    let mine = world.standing(space, world.me().id);
    let mut roles: Vec<&Role> = space
        .roles
        .values()
        .filter(|role| !role.is_everyone && role.managed_bot_id.is_none())
        .filter(|role| mine.can_manage_role_at(role.position))
        .collect();
    roles.sort_by_key(|role| std::cmp::Reverse(role.position));
    roles
}

/// Everything that can be done with a member of a space. `show` shows their small profile.
pub(crate) fn member_items(
    people: &People,
    space: SpaceId,
    user: UserId,
    show: impl Fn() + 'static,
) -> Vec<Item> {
    let people = *people;
    let known = people.desk.known.peek();
    let Some(world) = known.as_ref() else {
        return Vec::new();
    };
    let texts = people.texts;
    let get = |key: &str| texts.get(key);
    let rights = world.rights_over(space, user);
    let is_me = world.me().id == user;

    let mut items = vec![plain(get("spaces:members.menu.profile"), show)];
    if !is_me {
        items.push(plain(get("social:profile.sendMessage"), move || {
            people.write_to(user, || {});
        }));
    }
    if let Some(user) = world.person(user) {
        for step in Step::with(world.friendship(user.id), user) {
            items.push(plain(get(step.label()), move || {
                let step = step.clone();
                people.desk.request(move |api| step.take(api));
            }));
        }
    }
    items.push(Item::Line);
    if rights.nickname {
        items.push(plain(get("spaces:members.menu.nickname"), move || {
            people.ask(Question::Nickname(space, user));
        }));
    }
    let roles = roles_to_give(world, space);
    if rights.roles && !roles.is_empty() {
        items.push(Item::More {
            label: get("spaces:members.menu.roles"),
            icon: None,
            items: role_items(&people, space, user, &roles),
        });
    }
    items.push(Item::Line);
    if rights.kick {
        let ask = move || people.ask(Question::Kick(space, user));
        items.push(plain(get("spaces:settings.members.kick"), ask).danger());
    }
    if rights.ban {
        let ask = move || people.ask(Question::Ban(space, user));
        items.push(plain(get("spaces:settings.members.ban"), ask).danger());
    }
    items
}

fn role_items(people: &People, space: SpaceId, user: UserId, roles: &[&Role]) -> Vec<Item> {
    let people = *people;
    // The server is told all roles at once: a second change has to wait for the first.
    let is_busy = Rc::new(Cell::new(false));
    let items = roles.iter().map(|role| {
        let id = role.id;
        let is_busy = Rc::clone(&is_busy);
        let is_on = Memo::new(move || {
            let known = people.desk.known.read();
            held(known.as_ref(), space, user).contains(&id)
        });
        Item::Check {
            label: role.name.clone(),
            is_on,
            act: Rc::new(move |is_on| {
                if !is_busy.replace(true) {
                    set_role(&people, space, user, (id, is_on), Rc::clone(&is_busy));
                }
            }),
        }
    });
    items.collect()
}

fn held(world: Option<&World>, space: SpaceId, user: UserId) -> Vec<RoleId> {
    let roles = world
        .and_then(|world| world.space(space))
        .map_or_default(|space| space.roles_of(user));
    roles.into_iter().map(|role| role.id).collect()
}

/// Shows the change when the server made it.
fn set_role(
    people: &People,
    space: SpaceId,
    user: UserId,
    (role, is_on): (RoleId, bool),
    is_busy: Rc<Cell<bool>>,
) {
    let people = *people;
    let mut roles = held(people.desk.known.peek().as_ref(), space, user);
    roles.retain(|id| *id != role);
    if is_on {
        roles.push(role);
    }
    people.desk.request(move |api| async move {
        let answer = api.set_roles(space, user, &roles).await;
        is_busy.set(false);
        answer.map(|_| ())
    });
}
