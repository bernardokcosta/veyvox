//! What people and groups are called in a conversation, and in which colour.

use veyvox_client::world::{World, spaces::JoinedSpace};
use veyvox_domain::{
    ids::{ConversationId, RoleId, UserId},
    mentions::{Mentions, Reader, RoleMention},
};
use veyvox_protocol::{Author, AuthorId, Message, User};

/// The owner's colour if they chose none.
pub(crate) const OWNER: &str = "rgb(var(--accent-rose))";
/// A mention without a colour of its own.
const MENTION: &str = "#7c6cf6";
/// A mention of somebody who is not here.
const NOBODY: &str = "#a0a0aa";

/// How somebody is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Named {
    pub(crate) name: String,
    /// `None` for the colour of the text around it.
    pub(crate) color: Option<String>,
}

/// Whoever wrote a message, as it is shown next to it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Head {
    pub(super) named: Named,
    pub(super) id: String,
    /// Whose account it is. A webhook has none.
    pub(super) account: Option<UserId>,
    pub(super) picture: Option<String>,
    pub(super) color: Option<String>,
    pub(super) is_bot: bool,
    /// The own name of the webhook, if it wrote under another one.
    #[expect(
        clippy::option_option,
        reason = "a webhook under its own name is one too"
    )]
    pub(super) webhook: Option<Option<String>>,
}

impl Head {
    pub(super) fn of(world: &World, message: &Message) -> Self {
        let named = author(world, message);
        let account = match &message.user_id {
            AuthorId::Account(id) => Some(*id),
            AuthorId::Webhook(_) => None,
        };
        let known = account.and_then(|id| world.person(id));
        let webhook = message.webhook_id.is_some().then(|| {
            let own = message.webhook_name.clone();
            own.filter(|name| *name != named.name)
        });
        let (id, picture, color, is_bot) = match (&message.user, known) {
            (_, Some(user)) => face(user),
            (Author::Account(user), None) => face(user),
            (Author::Webhook(user), None) => face(user),
        };
        Self {
            named,
            id,
            account,
            picture,
            color,
            is_bot,
            webhook,
        }
    }

    /// The own one, before the server has the message.
    pub(super) fn mine(world: &World, place: ConversationId) -> Self {
        let me = world.me();
        let (id, picture, color, is_bot) = face(me);
        Self {
            named: person(world, place, me.id, me),
            id,
            account: Some(me.id),
            picture,
            color,
            is_bot,
            webhook: None,
        }
    }
}

fn face<Id: ToString>(user: &User<Id>) -> (String, Option<String>, Option<String>, bool) {
    let (picture, color) = (user.avatar.clone(), user.avatar_color.clone());
    (user.id.to_string(), picture, color, user.is_bot)
}

/// A mention as it is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Mentioned {
    Known(Named),
    /// It is nobody here. This is their colour.
    Unknown(&'static str),
}

/// The space a conversation is in.
pub(crate) fn space_of(world: &World, id: ConversationId) -> Option<&JoinedSpace> {
    world.channel(id).map(|(space, _)| space)
}

/// The author of a message: what they are called here, or what the message says.
pub(crate) fn author(world: &World, message: &Message) -> Named {
    match (&message.user, &message.user_id) {
        (Author::Account(user), AuthorId::Account(id)) => {
            person(world, message.place.channel_id, *id, user)
        }
        (Author::Account(user), AuthorId::Webhook(_)) => plain(user.shown_name()),
        (Author::Webhook(user), _) => plain(user.shown_name()),
    }
}

fn plain(name: &str) -> Named {
    Named {
        name: name.to_owned(),
        color: None,
    }
}

/// Somebody in a conversation. `told` is who they are if nobody knows them any more.
pub(crate) fn person(world: &World, place: ConversationId, id: UserId, told: &User) -> Named {
    let user = world.person(id).unwrap_or(told);
    let space = space_of(world, place);
    let nickname = space
        .and_then(|space| space.members.get(&id))
        .and_then(|member| member.nickname.as_deref())
        .filter(|name| !name.is_empty());
    Named {
        name: nickname.unwrap_or_else(|| user.shown_name()).to_owned(),
        color: space.and_then(|space| color(space, id)),
    }
}

/// The colour of somebody's name in a space.
pub(crate) fn color(space: &JoinedSpace, id: UserId) -> Option<String> {
    let role = space.roles_of(id).first().map(|role| role.color.clone());
    if id != space.space.owner_id {
        return role;
    }
    let display = &space.space.owner_display;
    role.filter(|_| !display.color_overrides_roles)
        .or_else(|| Some(owner_color(space)))
}

pub(crate) fn owner_color(space: &JoinedSpace) -> String {
    let own = space.space.owner_display.color.as_deref();
    own.unwrap_or(OWNER).to_owned()
}

/// Somebody who is mentioned. Only people of the conversation can be.
pub(crate) fn mentioned_person(world: &World, place: ConversationId, id: UserId) -> Mentioned {
    let is_here = match space_of(world, place) {
        Some(space) => space.members.contains_key(&id),
        None => world
            .conversation(place)
            .is_some_and(|conversation| conversation.members.contains(&id)),
    };
    match world.person(id).filter(|_| is_here) {
        Some(user) => {
            let named = person(world, place, id, user);
            Mentioned::Known(Named {
                color: named.color.or_else(|| Some(MENTION.to_owned())),
                ..named
            })
        }
        None => Mentioned::Unknown(NOBODY),
    }
}

/// What somebody is called whom one can mention in a conversation.
pub(super) fn mentionable(world: &World, place: ConversationId, id: UserId) -> Option<String> {
    match mentioned_person(world, place, id) {
        Mentioned::Known(named) => Some(named.name),
        Mentioned::Unknown(_) => None,
    }
}

/// A role that is mentioned. `owner` is what the owner is called without a title.
pub(crate) fn mentioned_role(
    world: &World,
    place: ConversationId,
    role: RoleMention,
    owner: &str,
) -> Mentioned {
    let Some(space) = space_of(world, place) else {
        return Mentioned::Unknown(NOBODY);
    };
    match role {
        RoleMention::Owner => {
            let title = space.space.owner_title.as_deref();
            Mentioned::Known(Named {
                name: title.unwrap_or(owner).to_owned(),
                color: Some(owner_color(space)),
            })
        }
        RoleMention::Role(id) => match space.roles.get(&id) {
            Some(role) => {
                let is_color = role.color.starts_with('#') && role.color.len() == 7;
                Mentioned::Known(Named {
                    name: role.name.trim_start_matches('@').to_owned(),
                    color: Some(if is_color {
                        role.color.clone()
                    } else {
                        MENTION.to_owned()
                    }),
                })
            }
            None => Mentioned::Unknown(NOBODY),
        },
    }
}

/// `@everyone` and `@here`.
pub(crate) fn everyone(word: String) -> Named {
    Named {
        name: word,
        color: Some(MENTION.to_owned()),
    }
}

/// Whether a message means the one who reads it. Whom a role or everyone means, the server
/// says, which checked that the author may.
pub(crate) fn means_me(world: &World, message: &Message) -> bool {
    let me = world.me().id;
    let space = space_of(world, message.place.channel_id);
    let roles: Vec<RoleId> = space
        .and_then(|space| space.members.get(&me))
        .map_or_default(|member| member.roles.clone());
    let written = Mentions::parse(message.content.as_deref().unwrap_or_default());
    let mentions = Mentions {
        users: written.users,
        roles: message.mention_role_ids.iter().flatten().copied().collect(),
        everyone: message.mention_everyone.unwrap_or_default(),
    };
    mentions.reach(&Reader {
        user_id: me,
        roles: &roles,
        is_owner: space.is_some_and(|space| space.space.owner_id == me),
        suppresses_everyone: false,
        suppresses_roles: false,
    })
}
