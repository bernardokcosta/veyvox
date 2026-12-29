//! Entering spaces, and moving what is in them and around them.

use rstest::rstest;
use serde_json::{Value, json};
use veyvox_domain::{
    ids::{CategoryId, RoleId},
    permissions::Permissions,
};
use veyvox_protocol::{Role, channels::NewLayout};

use super::{
    arrangement::{Arrangement, Piece, Side},
    channel_order::{CategorySpot, ChannelSpot},
    ranks::RoleLock,
    tests::{
        BOB, GENERAL, ME, SPACE, VOICE, channel, folder, hear, member, rail, role, space, with,
        world, world_of,
    },
    *,
};

const FOLDER: &str = "5000000000";

fn id(id: u64) -> SpaceId {
    SpaceId::new(id)
}

fn arranged() -> World {
    world_of(
        &["10", "11", "12", "13"],
        json!({
            "spaceLayout": [
                { "t": "s", "id": "13" }, { "t": "f", "id": FOLDER }, { "t": "s", "id": "11" },
            ],
            "folders": [folder(FOLDER, &["12", "10"])],
        }),
    )
}

fn folder_piece() -> Piece {
    Piece::Folder(FOLDER.parse().unwrap())
}

#[rstest]
#[case::space_up(Piece::Space(id(11)), Side::Before, Piece::Space(id(13)), &["11", "13", "[12, 10]"])]
#[case::folder_down(folder_piece(), Side::After, Piece::Space(id(11)), &["13", "11", "[12, 10]"])]
#[case::into_a_folder(Piece::Space(id(13)), Side::Into, folder_piece(), &["[12, 10, 13]", "11"])]
#[case::onto_a_space(Piece::Space(id(13)), Side::Into, Piece::Space(id(11)), &["[12, 10]", "[11, 13]"])]
#[case::out_of_a_folder(Piece::Space(id(12)), Side::After, Piece::Space(id(11)), &["13", "10", "11", "12"])]
fn a_space_goes_where_it_is_dropped(
    #[case] what: Piece,
    #[case] side: Side,
    #[case] target: Piece,
    #[case] expected: &[&str],
) {
    let mut world = arranged();
    let new = Arrangement::of(&world).moved(what, side, target).unwrap();

    world.arrange_spaces(&new);

    assert_eq!(rail(&world), expected);
}

#[rstest]
#[case::onto_itself(Piece::Space(id(13)), Side::Into, Piece::Space(id(13)))]
#[case::where_it_is(Piece::Space(id(13)), Side::Before, folder_piece())]
#[case::a_folder_into_a_space(folder_piece(), Side::Into, Piece::Space(id(13)))]
#[case::something_unknown(Piece::Space(id(99)), Side::After, Piece::Space(id(13)))]
fn a_move_that_changes_nothing_is_none(
    #[case] what: Piece,
    #[case] side: Side,
    #[case] target: Piece,
) {
    assert_eq!(Arrangement::of(&arranged()).moved(what, side, target), None);
}

#[test]
fn a_folder_can_be_sorted_named_and_dissolved() {
    let mut world = arranged();
    let own: ItemId = FOLDER.parse().unwrap();
    let now = Arrangement::of(&world);

    let sorted = now.moved_within(own, id(12), Side::After, id(10)).unwrap();
    let named = sorted.renamed(own, "  Work ").unwrap();
    world.arrange_spaces(&named);
    assert_eq!(rail(&world), ["13", "[10, 12]", "11"]);
    assert_eq!(world.sidebar().folders[0].name.as_deref(), Some("Work"));

    let dissolved = Arrangement::of(&world).ungrouped(own).unwrap();
    world.arrange_spaces(&dissolved);
    assert_eq!(rail(&world), ["13", "10", "12", "11"]);
}

#[test]
fn a_space_can_get_a_folder_of_its_own() {
    let own: ItemId = FOLDER.parse().unwrap();
    let mut world = arranged();
    let before = Arrangement::of(&world);
    assert_eq!(before.folder_of(id(12)), Some(own));
    assert_eq!(before.folder_of(id(13)), None);
    assert_eq!(before.folders().collect::<Vec<_>>(), [(own, None)]);

    let after = before.put_in_folder(id(13)).unwrap();
    world.arrange_spaces(&after);
    assert_eq!(rail(&world), ["[13]", "[12, 10]", "11"]);
    assert_eq!(after.folders().count(), 2);
    // It is in one already.
    assert_eq!(after.put_in_folder(id(13)), None);
}

#[test]
fn the_server_names_a_new_folder() {
    let mut world = world_of(&["10", "11"], json!({}));
    let new = Arrangement::of(&world)
        .moved(Piece::Space(id(11)), Side::Into, Piece::Space(id(10)))
        .unwrap();

    let request = serde_json::to_value(world.arrange_spaces(&new)).unwrap();
    assert_eq!(request["items"], json!([{ "t": "f", "id": "new:1" }]));
    assert_eq!(request["folders"]["new:1"]["spaceIds"], json!(["10", "11"]));

    let answer = json!({
        "items": [{ "t": "f", "id": FOLDER }], "folders": [folder(FOLDER, &["10", "11"])],
        "updatedAt": request["updatedAt"],
    });
    world.spaces_arranged(serde_json::from_value(answer).unwrap());
    assert_eq!(
        Arrangement::of(&world).pieces().collect::<Vec<_>>(),
        [folder_piece()]
    );
}

#[test]
fn an_order_the_server_did_not_take_goes_back_unless_there_is_a_newer_one() {
    let mut world = arranged();
    let before = Arrangement::of(&world);
    let first = before.moved(Piece::Space(id(11)), Side::Before, Piece::Space(id(13)));
    let second = before.moved(Piece::Space(id(11)), Side::After, Piece::Space(id(13)));

    let one = world.arrange_spaces(&first.unwrap());
    let two = world.arrange_spaces(&second.unwrap());
    world.spaces_not_arranged(&before, one.updated_at.unwrap());
    assert_eq!(rail(&world), ["13", "11", "[12, 10]"]);

    world.spaces_not_arranged(&before, two.updated_at.unwrap());
    assert_eq!(rail(&world), ["13", "[12, 10]", "11"]);
}

#[test]
fn a_space_is_there_as_soon_as_one_entered_it() {
    let mut world = world_of(&[], json!({}));
    let joined = json!({ "type": "member_joined", "spaceId": "10", "member": member(1, &[]) });
    // From another device: only the name of the space is known.
    assert_eq!(hear(&mut world, joined), [Need::Space(SPACE)]);

    let full = space(&[channel(GENERAL, "text", 0, None)]);
    let needs = world.space_joined(serde_json::from_value(full).unwrap());

    assert_eq!(needs, [Need::Counts(vec![GENERAL])]);
    assert!(world.space(SPACE).is_some());
}

#[test]
fn somebody_who_asks_to_be_let_in_is_noticed() {
    let mut world = world();
    assert_eq!(world.askings(SPACE), 0);

    hear(
        &mut world,
        json!({ "type": "join_request_received", "request": {
            "id": "1", "spaceId": "10", "userId": "3", "message": null, "status": "pending",
            "decidedBy": null, "createdAt": 0, "decidedAt": null,
        }}),
    );

    assert_eq!(world.askings(SPACE), 1);
}

/// `20` for a channel, under the category it is in.
fn channels(world: &World) -> Vec<(Option<u64>, Vec<u64>)> {
    let sections = world.space(SPACE).unwrap().sections().into_iter();
    sections
        .map(|section| {
            let channels = section.channels.iter().map(|channel| channel.id.get());
            (section.category.map(|it| it.id.get()), channels.collect())
        })
        .collect()
}

fn with_channels(channels: &[Value]) -> World {
    world_of(&["10"], json!({ "spaces": [space(channels)] }))
}

fn move_with(world: &mut World, find: impl FnOnce(&JoinedSpace) -> Option<NewLayout>) {
    let layout = find(world.space(SPACE).unwrap()).unwrap();
    world.arrange_channels(SPACE, &layout);
}

#[test]
fn a_channel_goes_beside_another_or_to_the_top_of_a_category() {
    let third = ConversationId::new(22);
    // The category 41 is above 40.
    let mut world = with_channels(&[
        channel(GENERAL, "text", 0, None),
        channel(VOICE, "voice", 1, Some("40")),
        channel(third, "text", 2, Some("40")),
    ]);

    move_with(&mut world, |space| {
        space.with_channel_at(GENERAL, ChannelSpot::After(VOICE))
    });
    assert_eq!(
        channels(&world),
        [(Some(41), vec![]), (Some(40), vec![21, 20, 22])]
    );

    move_with(&mut world, |space| {
        space.with_channel_at(third, ChannelSpot::Under(CategoryId::new(40)))
    });
    assert_eq!(
        channels(&world),
        [(Some(41), vec![]), (Some(40), vec![22, 21, 20])]
    );

    let there = world.space(SPACE).unwrap();
    assert_eq!(
        there.with_channel_at(VOICE, ChannelSpot::After(third)),
        None
    );
}

#[test]
fn a_category_goes_beside_another_with_its_channels() {
    let mut world = with_channels(&[channel(GENERAL, "text", 0, Some("40"))]);

    move_with(&mut world, |space| {
        space.with_category_at(
            CategoryId::new(40),
            CategorySpot::Before(CategoryId::new(41)),
        )
    });

    assert_eq!(channels(&world), [(Some(40), vec![20]), (Some(41), vec![])]);
}

/// `ME` has the role 11, the owner is `BOB`, and somebody else has these roles.
fn ranked(roles: &[Value], can: Permissions) -> World {
    let everybody = [
        member(1, &[role(10, 0), role(11, 2)]),
        member(2, &[role(10, 0)]),
        member(3, roles),
    ];
    let known = [role(10, 0), role(11, 2), role(12, 1), role(13, 3)];
    let full = with(
        space(&[]),
        json!({ "members": everybody, "roles": known, "myPermissions": can }),
    );
    world_of(&["10"], json!({ "spaces": [full] }))
}

#[rstest]
#[case::below(12, true)]
#[case::the_same(11, false)]
#[case::above(13, false)]
fn one_acts_on_whoever_ranks_below(#[case] role_id: u64, #[case] expected: bool) {
    let position = [2, 1, 3][usize::try_from(role_id - 11).unwrap()];
    let world = ranked(&[role(role_id, position)], Permissions::MANAGE_ROLES);
    let space = world.space(SPACE).unwrap();
    let other = UserId::new(3);

    assert_eq!(world.outranks(space, other), expected);
    assert_eq!(world.outranks_role(space, RoleId::new(role_id)), expected);
    assert_eq!(world.can_change_roles_of(space, other), expected);
    assert!(!world.outranks(space, BOB));
}

#[test]
fn the_roles_of_the_owner_are_open_to_who_manages_roles_and_ones_own_are_not() {
    let world = ranked(&[], Permissions::MANAGE_ROLES);
    let space = world.space(SPACE).unwrap();
    assert!(world.can_change_roles_of(space, BOB));
    assert!(!world.can_change_roles_of(space, ME));

    let world = ranked(&[], Permissions::empty());
    let space = world.space(SPACE).unwrap();
    assert!(!world.can_change_roles_of(space, BOB));
}

#[test]
fn roles_are_listed_from_the_highest_to_the_one_everybody_has() {
    let world = ranked(&[], Permissions::empty());
    let ranked = world.space(SPACE).unwrap().ranked_roles();
    let ids: Vec<_> = ranked.into_iter().map(|role| role.id.get()).collect();

    assert_eq!(ids, [13, 11, 12, 10]);
}

#[test]
fn a_role_with_more_than_one_may_cannot_be_given_but_taken() {
    let strong = json!({
        "id": "12", "spaceId": "10", "name": "r", "color": "#ffffff", "position": 1,
        "permissions": "1", "isEveryone": false, "mentionable": false, "hoisted": false,
        "createdAt": 0,
    });
    let mut world = ranked(std::slice::from_ref(&strong), Permissions::MANAGE_ROLES);
    let role: Role = serde_json::from_value(strong).unwrap();
    world.role_saved(SPACE, role.clone());
    let space = world.space(SPACE).unwrap();
    let high = &space.roles[&RoleId::new(13)];

    assert_eq!(world.role_lock(space, &role, UserId::new(3)), None);
    let lock = world.role_lock(space, &role, BOB);
    assert_eq!(lock, Some(RoleLock::Unheld));
    let lock = world.role_lock(space, high, BOB);
    assert_eq!(lock, Some(RoleLock::Rank));

    let managed = Role {
        managed_bot_id: Some(BOB),
        ..role
    };
    let lock = world.role_lock(space, &managed, BOB);
    assert_eq!(lock, Some(RoleLock::Managed));
}

#[test]
fn who_can_make_spaces_changes_while_somebody_looks() {
    let mut world = world();
    assert!(world.can_create_spaces());

    let event = json!({ "type": "instance_settings_updated", "spaceCreationOpen": false });
    hear(&mut world, event);

    assert!(!world.can_create_spaces());
}

#[test]
fn everybody_in_the_calls_of_a_space_is_there_once() {
    let mut world = world();
    let join = json!({
        "type": "voice_state_update", "channelId": VOICE, "userId": "2", "action": "join",
    });
    hear(&mut world, join.clone());
    hear(&mut world, join);

    let space = world.space(SPACE).unwrap();
    let people = world.people_in_calls(space);
    assert_eq!(people.iter().filter(|id| **id == BOB).count(), 1);
}

#[test]
fn a_folder_has_its_spaces_in_order() {
    let arrangement = Arrangement::of(&arranged());
    assert_eq!(
        arrangement.inside(FOLDER.parse().unwrap()),
        [id(12), id(10)]
    );
    assert_eq!(arrangement.inside(ItemId::new(1)), []);
}
