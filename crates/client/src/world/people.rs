//! What two people are to each other, how a space lists its members, and what one may do to
//! them. The server decides; this says what is worth offering.

use std::collections::{BTreeMap, BTreeSet};

use veyvox_domain::{
    ids::{ItemId, RoleId, SpaceId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::{Role, Status};

use super::{World, spaces::JoinedSpace};

/// What somebody is to whoever is signed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Friendship {
    /// It is the own account.
    Myself,
    /// They are friends.
    Friends,
    /// They were asked, with this request.
    Asked(ItemId),
    /// They asked, with this request.
    Asks(ItemId),
    /// Nothing yet.
    None,
}

/// What a group of members has in common.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heading<'a> {
    /// They own the space.
    Owner,
    /// Their highest role that is shown apart.
    Role(&'a Role),
    /// They are there and nothing else.
    Online,
}

/// The members of a space, as its list shows them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Roster<'a> {
    /// Whoever is there: the owner, then the highest roles first.
    pub groups: Vec<(Heading<'a>, Vec<UserId>)>,
    /// Whoever is not.
    pub offline: Vec<UserId>,
}

/// What one may do to a member of a space.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is an entry of a menu of its own"
)]
pub struct MemberRights {
    /// Call them something else.
    pub nickname: bool,
    /// Give and take roles.
    pub roles: bool,
    /// Take them out.
    pub kick: bool,
    /// Keep them out.
    pub ban: bool,
}

impl World {
    /// What somebody is to whoever is signed in.
    #[must_use]
    pub fn friendship(&self, id: UserId) -> Friendship {
        if id == self.me.id {
            return Friendship::Myself;
        }
        if self.friends.contains_key(&id) {
            return Friendship::Friends;
        }
        let me = self.me.id;
        self.requests
            .values()
            .find_map(|request| match (request.from_id, request.to_id) {
                (from, to) if from == me && to == id => Some(Friendship::Asked(request.id)),
                (from, to) if from == id && to == me => Some(Friendship::Asks(request.id)),
                _ => None,
            })
            .unwrap_or(Friendship::None)
    }

    /// The members of a space, or only those among `shown`.
    #[must_use]
    pub fn roster<'a>(
        &self,
        space: &'a JoinedSpace,
        shown: Option<&BTreeSet<UserId>>,
    ) -> Roster<'a> {
        let mut roster = Roster::default();
        let mut owner = Vec::new();
        let mut online = Vec::new();
        let mut apart = BTreeMap::<(i64, RoleId), (&Role, Vec<UserId>)>::new();
        for id in space.members.keys().copied() {
            if shown.is_some_and(|shown| !shown.contains(&id)) {
                continue;
            }
            let Some(user) = self.people.get(&id) else {
                continue;
            };
            if user.status == Status::Offline {
                roster.offline.push(id);
            } else if id == space.space.owner_id && space.space.owner_display.hoisted {
                owner.push(id);
            } else if let Some(role) = space.roles_of(id).into_iter().find(|role| role.hoisted) {
                let place = (role.position, role.id);
                let (_, members) = apart.entry(place).or_insert((role, Vec::new()));
                members.push(id);
            } else {
                online.push(id);
            }
        }

        let apart = apart.into_values().rev();
        roster.groups = std::iter::once((Heading::Owner, owner))
            .chain(apart.map(|(role, members)| (Heading::Role(role), members)))
            .chain([(Heading::Online, online)])
            .filter(|(_, members)| !members.is_empty())
            .collect();
        roster
    }

    /// What one may do to a member of a space.
    #[must_use]
    pub fn rights_over(&self, space_id: SpaceId, id: UserId) -> MemberRights {
        let Some(space) = self.spaces.get(&space_id) else {
            return MemberRights::default();
        };
        if !space.members.contains_key(&id) {
            return MemberRights::default();
        }
        let is_me = id == self.me.id;
        let can = |permission| space.my_permissions.contains(permission);
        let can_act = self.outranks(space, id);
        MemberRights {
            nickname: is_me || (can_act && can(Permissions::MANAGE_SPACE)),
            roles: self.can_change_roles_of(space, id),
            kick: can_act && can(Permissions::KICK_MEMBERS),
            ban: can_act && can(Permissions::BAN_MEMBERS),
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use serde_json::{Value, json};

    use super::{super::tests, *};

    const SPACE: SpaceId = SpaceId::new(10);
    const ME: UserId = UserId::new(1);
    const BOB: UserId = UserId::new(2);
    const CAROL: UserId = UserId::new(3);
    const DAVE: UserId = UserId::new(4);

    fn user(id: u64, status: &str, is_admin: bool) -> Value {
        json!({
            "id": id.to_string(), "username": format!("user{id}"), "displayName": null,
            "avatar": null, "banner": null, "accentColor": null, "avatarColor": null,
            "bio": null, "status": status, "customStatus": null, "isAdmin": is_admin,
            "isBot": false, "discoverable": false, "profileUpdatedAt": 0, "createdAt": 0,
        })
    }

    fn role(id: u64, position: i64, is_apart: bool) -> Value {
        json!({
            "id": id.to_string(), "spaceId": "10", "name": format!("role{id}"),
            "color": "#ffffff", "position": position, "isEveryone": id == 10,
            "mentionable": false, "hoisted": is_apart, "createdAt": 0,
        })
    }

    fn member(user: &Value, roles: &[Value]) -> Value {
        json!({
            "spaceId": "10", "userId": user["id"], "nickname": null, "joinedAt": 0,
            "user": user, "roles": roles,
        })
    }

    /// A space of `owner` with two roles: 11 is lower and not shown apart, 12 is higher.
    fn world(owner: UserId, permissions: Permissions, members: &[Value]) -> World {
        let roles = [role(10, 0, false), role(11, 1, false), role(12, 2, true)];
        tests::with_space(json!({
            "ownerId": owner.to_string(), "myPermissions": permissions,
            "ownerDisplay": {
                "hoisted": true, "color": null, "colorOverridesRoles": false, "crown": true,
                "mentionable": true,
            },
            "members": members, "roles": roles,
        }))
    }

    fn shape(world: &World, shown: Option<&BTreeSet<UserId>>) -> Vec<(String, Vec<UserId>)> {
        let space = world.space(SPACE).unwrap();
        let roster = world.roster(space, shown);
        let groups = roster.groups.into_iter().map(|(heading, members)| {
            let name = match heading {
                Heading::Owner => "owner".to_owned(),
                Heading::Role(role) => role.name.clone(),
                Heading::Online => "online".to_owned(),
            };
            (name, members)
        });
        groups
            .chain([("offline".to_owned(), roster.offline)])
            .collect()
    }

    #[test]
    fn members_are_listed_under_their_highest_role_that_is_shown_apart() {
        let members = [
            member(&user(1, "online", false), &[role(11, 1, false)]),
            member(&user(2, "idle", false), &[role(12, 2, true)]),
            member(&user(3, "online", false), &[role(12, 2, true)]),
            member(&user(4, "offline", false), &[role(12, 2, true)]),
        ];
        let world = world(BOB, Permissions::empty(), &members);

        assert_eq!(
            shape(&world, None),
            [
                ("owner".to_owned(), vec![BOB]),
                ("role12".to_owned(), vec![CAROL]),
                ("online".to_owned(), vec![ME]),
                ("offline".to_owned(), vec![DAVE]),
            ]
        );
    }

    #[test]
    fn only_those_who_see_the_channel_are_listed() {
        let members = [
            member(&user(1, "online", false), &[]),
            member(&user(2, "online", false), &[]),
        ];
        let world = world(BOB, Permissions::empty(), &members);

        let shown = BTreeSet::from([ME]);
        assert_eq!(
            shape(&world, Some(&shown)),
            [
                ("online".to_owned(), vec![ME]),
                ("offline".to_owned(), vec![])
            ]
        );
    }

    #[rstest]
    #[case::nobody_acts_on_the_owner(BOB, MemberRights { roles: true, ..MemberRights::default() })]
    #[case::a_lower_rank(CAROL, MemberRights { nickname: true, roles: true, kick: true, ban: true })]
    #[case::the_same_rank(DAVE, MemberRights::default())]
    #[case::oneself(ME, MemberRights { nickname: true, ..MemberRights::default() })]
    #[case::a_stranger(UserId::new(9), MemberRights::default())]
    fn what_a_moderator_may_do_follows_the_ranks(
        #[case] whom: UserId,
        #[case] rights: MemberRights,
    ) {
        let members = [
            member(&user(1, "online", false), &[role(12, 2, true)]),
            member(&user(2, "online", false), &[]),
            member(&user(3, "online", false), &[role(11, 1, false)]),
            member(&user(4, "online", false), &[role(12, 2, true)]),
        ];
        let world = world(BOB, Permissions::all(), &members);

        assert_eq!(world.rights_over(SPACE, whom), rights);
    }

    #[test]
    fn a_rank_without_permissions_allows_nothing() {
        let members = [
            member(&user(1, "online", false), &[role(12, 2, true)]),
            member(&user(3, "online", false), &[]),
        ];
        let world = world(BOB, Permissions::empty(), &members);

        assert_eq!(world.rights_over(SPACE, CAROL), MemberRights::default());
    }

    #[test]
    fn a_request_says_who_asked() {
        let request = |id: u64, from: UserId, to: UserId| {
            serde_json::from_value(json!({
                "id": id.to_string(), "fromId": from, "toId": to, "status": "pending",
                "createdAt": 0,
            }))
            .unwrap()
        };
        let mut world = world(BOB, Permissions::empty(), &[]);
        world.requests_loaded(vec![request(1, ME, CAROL), request(2, DAVE, ME)]);

        assert_eq!(world.friendship(ME), Friendship::Myself);
        assert_eq!(world.friendship(BOB), Friendship::None);
        assert_eq!(world.friendship(CAROL), Friendship::Asked(ItemId::new(1)));
        assert_eq!(world.friendship(DAVE), Friendship::Asks(ItemId::new(2)));
    }
}
