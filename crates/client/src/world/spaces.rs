//! The spaces somebody is in, with what they see of each.

use std::collections::BTreeMap;

use veyvox_domain::{
    ids::{CategoryId, ConversationId, RoleId, SpaceId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::{Category, Channel, FullSpace, Member, Role, Space, User};

/// A space as this account sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinedSpace {
    /// The space.
    pub space: Space,
    /// What the account can do in it.
    pub my_permissions: Permissions,
    /// The channels it sees.
    pub channels: BTreeMap<ConversationId, Channel>,
    /// Every category.
    pub categories: BTreeMap<CategoryId, Category>,
    /// Every role.
    pub roles: BTreeMap<RoleId, Role>,
    /// Everybody in it. Who they are is in [`World::person`](super::World::person).
    pub members: BTreeMap<UserId, Membership>,
}

/// What is special about somebody in one space.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Membership {
    /// The name they have here.
    pub nickname: Option<String>,
    /// When they joined.
    pub joined_at: i64,
    /// Their roles.
    pub roles: Vec<RoleId>,
}

/// Channels under their category, in the order in which they are shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section<'a> {
    /// `None` for the channels without one, which come first.
    pub category: Option<&'a Category>,
    /// Its channels.
    pub channels: Vec<&'a Channel>,
}

impl JoinedSpace {
    /// Takes over what the server sent, and hands the people in it to `meet`.
    pub(super) fn new(full: FullSpace, mut meet: impl FnMut(User)) -> Self {
        let mut space = Self {
            space: full.space,
            my_permissions: full.my_permissions,
            channels: by_id(full.channels, |channel| channel.id),
            categories: by_id(full.categories, |category| category.id),
            roles: by_id(full.roles, |role| role.id),
            members: BTreeMap::new(),
        };
        for member in full.members {
            meet(space.add_member(member));
        }
        space
    }

    /// The channels as the sidebar shows them. A category without any channel one sees
    /// is among them.
    #[must_use]
    pub fn sections(&self) -> Vec<Section<'_>> {
        let mut categories: Vec<_> = self.categories.values().collect();
        categories.sort_by_key(|category| (category.position, category.id));

        let mut sections = Vec::with_capacity(categories.len() + 1);
        for category in std::iter::once(None).chain(categories.into_iter().map(Some)) {
            let mut channels: Vec<_> = self
                .channels
                .values()
                .filter(|channel| {
                    let known = channel
                        .category_id
                        .filter(|id| self.categories.contains_key(id));
                    known == category.map(|category| category.id)
                })
                .collect();
            channels.sort_by_key(|channel| (channel.position, channel.id));
            if category.is_some() || !channels.is_empty() {
                sections.push(Section { category, channels });
            }
        }
        sections
    }

    /// The roles of somebody, highest first, without the one that everybody has.
    #[must_use]
    pub fn roles_of(&self, user_id: UserId) -> Vec<&Role> {
        let mut roles: Vec<_> = self
            .members
            .get(&user_id)
            .into_iter()
            .flat_map(|member| &member.roles)
            .filter_map(|id| self.roles.get(id))
            .filter(|role| !role.is_everyone)
            .collect();
        roles.sort_by_key(|role| std::cmp::Reverse(role.position));
        roles
    }

    /// Adds somebody or changes what is known of them here. Returns who they are.
    pub(super) fn add_member(&mut self, member: Member) -> User {
        let roles = member.roles.iter().map(|role| role.id).collect();
        for role in member.roles {
            self.roles.entry(role.id).or_insert(role);
        }
        self.members.insert(
            member.user_id,
            Membership {
                nickname: member.nickname,
                joined_at: member.joined_at,
                roles,
            },
        );
        member.user
    }

    /// Adds a channel or changes it. What an event leaves out stays as it was.
    pub(super) fn put_channel(&mut self, mut channel: Channel) {
        if let Some(known) = self.channels.get(&channel.id) {
            channel.last_message_id = channel.last_message_id.or(known.last_message_id);
            channel.my_permissions = channel.my_permissions.or(known.my_permissions);
        }
        self.channels.insert(channel.id, channel);
    }

    /// All channels and categories anew. Returns the channels that are gone.
    pub(super) fn arrange(
        &mut self,
        channels: Vec<Channel>,
        categories: Vec<Category>,
    ) -> Vec<ConversationId> {
        let mut gone = std::mem::take(&mut self.channels);
        for mut channel in channels {
            if let Some(known) = gone.remove(&channel.id) {
                channel.last_message_id = channel.last_message_id.or(known.last_message_id);
                channel.my_permissions = channel.my_permissions.or(known.my_permissions);
            }
            self.channels.insert(channel.id, channel);
        }
        self.categories = by_id(categories, |category| category.id);
        gone.into_keys().collect()
    }

    pub(super) fn remove_category(&mut self, id: CategoryId) {
        self.categories.remove(&id);
        for channel in self.channels.values_mut() {
            channel.category_id.take_if(|category| *category == id);
        }
    }

    /// Its id.
    #[must_use]
    pub const fn id(&self) -> SpaceId {
        self.space.id
    }
}

fn by_id<Id: Ord, Row>(rows: Vec<Row>, id: impl Fn(&Row) -> Id) -> BTreeMap<Id, Row> {
    rows.into_iter().map(|row| (id(&row), row)).collect()
}
