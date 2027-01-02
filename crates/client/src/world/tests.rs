use serde_json::{Value, json};

use super::*;

pub(super) use super::fixtures::*;

pub(super) fn message(id: u64, place: ConversationId, from: u64, fields: Value) -> Value {
    let message = json!({
        "id": id.to_string(), "channelId": place, "userId": from.to_string(),
        "replyToId": null, "content": "hi", "type": "user", "editedAt": null, "createdAt": id,
        "user": user(from), "attachments": [], "embeds": [], "reactions": [],
    });
    with(message, fields)
}

pub(super) fn posted(id: u64, from: u64, fields: Value) -> Value {
    json!({ "type": "message_created", "message": message(id, GENERAL, from, fields) })
}

pub(super) fn direct(id: u64, place: ConversationId, fields: Value) -> Value {
    let message = with(
        message(id, place, 2, fields),
        json!({ "dmChannelId": place }),
    );
    json!({ "type": "dm_message_created", "message": message })
}

/// Messages and mentions that are unread in the first channel.
fn unread(world: &World) -> (Option<u32>, u32) {
    let unread = world.unread();
    (unread.messages(GENERAL), unread.mentions(GENERAL))
}

#[test]
fn a_session_starts_with_what_ready_says() {
    let world = world();

    assert_eq!(world.me().id, ME);
    assert!(world.me().own.is_some());
    assert_eq!(world.person(ME).unwrap().own, None);
    assert_eq!(world.person(BOB).unwrap().username, "user2");
    assert_eq!(world.channel(GENERAL).unwrap().0.id(), SPACE);
    assert!(world.unread().is_unread(GENERAL));
    assert!(!world.unread().is_unread(TALK));
    assert_eq!(world.calls().room(VOICE).unwrap().people, [BOB]);
}

#[test]
fn channels_are_shown_by_category_and_position() {
    let mut world = world();
    for (id, position, category) in [(22, 0, Some("40")), (23, 5, Some("99")), (24, 1, None)] {
        let channel = channel(ConversationId::new(id), "text", position, category);
        hear(
            &mut world,
            json!({ "type": "channel_created", "channel": channel, "spaceId": "10" }),
        );
    }

    let shown: Vec<_> = world
        .space(SPACE)
        .unwrap()
        .sections()
        .into_iter()
        .map(|section| {
            let channels: Vec<_> = section.channels.iter().map(|it| it.id.get()).collect();
            (section.category.map(|it| it.name.as_str()), channels)
        })
        .collect();

    assert_eq!(
        shown,
        [
            (None, vec![20, 24, 23]),
            (Some("41"), vec![]),
            (Some("40"), vec![22, 21]),
        ]
    );
}

#[test]
fn a_channel_keeps_what_a_change_leaves_out() {
    let mut world = world();
    let renamed = with(channel(GENERAL, "text", 0, None), json!({ "name": "new" }));

    hear(
        &mut world,
        json!({ "type": "channel_updated", "channel": renamed, "spaceId": "10" }),
    );

    let (_, channel) = world.channel(GENERAL).unwrap();
    assert_eq!(channel.name, "new");
    assert!(channel.my_permissions.is_some());
    assert!(channel.last_message_id.is_some());
}

#[test]
fn channels_that_are_not_in_a_new_layout_are_gone() {
    let mut world = world();

    hear(
        &mut world,
        json!({
            "type": "channel_layout_updated", "spaceId": "10",
            "channels": [channel(GENERAL, "text", 3, None)], "categories": [],
        }),
    );

    assert!(world.channel(VOICE).is_none());
    assert!(world.calls().room(VOICE).is_none());
    assert_eq!(world.channel(GENERAL).unwrap().1.position, 3);
}

#[test]
fn a_message_is_counted_once_and_an_own_one_never() {
    let mut world = world();

    // It was in `ready` already.
    hear(&mut world, posted(100, 2, json!({})));
    assert_eq!(unread(&world), (Some(1), 0));

    hear(&mut world, posted(101, 2, json!({})));
    hear(&mut world, posted(101, 2, json!({})));
    hear(&mut world, posted(102, 1, json!({})));
    hear(&mut world, posted(103, 2, json!({ "type": "system" })));
    assert_eq!(unread(&world), (Some(2), 0));
}

#[test]
fn a_poke_is_a_line_of_the_channel_that_nobody_has_to_read() {
    let mut world = world();
    let before = unread(&world);
    world.look(GENERAL, history::Window::Newest);
    world.messages_loaded(GENERAL, history::Window::Newest, Some(Vec::new()));

    let content = r#"{"event":"channel_poke","targetUserId":"1","targetDisplayName":"a"}"#;
    let fields = json!({ "type": "system", "content": content });
    hear(
        &mut world,
        json!({ "type": "channel_poke", "message": message(104, GENERAL, 2, fields) }),
    );

    assert_eq!(unread(&world), before);
    let there = world.history(GENERAL).unwrap().messages();
    assert_eq!(there.last().unwrap().id.get(), 104);
}

#[test]
fn counting_stops_at_the_limit() {
    let mut world = world();
    for id in 0..200 {
        hear(
            &mut world,
            posted(1000 + id, 2, json!({ "content": "<@1>" })),
        );
    }

    assert_eq!(unread(&world), (Some(unread::MAX_COUNT), unread::MAX_COUNT));
}

#[test]
fn only_what_the_server_lets_through_mentions_a_group() {
    let mut world = world();
    let texts = [
        (json!({ "content": "<@1>" }), 1),
        (json!({ "content": "`<@1>`" }), 1),
        (json!({ "content": "@everyone <@&11>" }), 1),
        (
            json!({ "content": "@everyone", "mentionEveryone": true }),
            2,
        ),
        (json!({ "content": "<@&11>", "mentionRoleIds": ["11"] }), 3),
        (
            json!({ "content": "<@&12>", "mentionRoleIds": ["12", "owner"] }),
            3,
        ),
    ];

    for (id, (fields, mentions)) in texts.into_iter().enumerate() {
        let text = fields.to_string();
        hear(&mut world, posted(200 + id as u64, 2, fields));
        assert_eq!(unread(&world).1, mentions, "after {text}");
    }
}

#[test]
fn suppressed_mentions_do_not_count_but_direct_ones_do() {
    let mut world = world();
    let setting = json!({
        "spaceId": "10", "channelId": null, "level": null, "muted": false, "mutedUntil": null,
        "suppressEveryone": true, "suppressRoles": true, "updatedAt": 0,
    });
    let needs = hear(
        &mut world,
        json!({ "type": "notification_settings_updated", "setting": setting }),
    );
    assert_eq!(needs, [Need::Counts(vec![GENERAL])]);

    hear(
        &mut world,
        posted(
            200,
            2,
            json!({ "mentionEveryone": true, "mentionRoleIds": ["11"] }),
        ),
    );
    assert_eq!(unread(&world), (Some(2), 0));
    hear(&mut world, posted(201, 2, json!({ "content": "<@1>" })));
    assert_eq!(unread(&world), (Some(3), 1));
}

#[test]
fn reading_never_goes_back_but_marking_does() {
    let mut world = world();
    let ack = |id: &str| json!({ "type": "channel_ack", "channelId": GENERAL, "messageId": id });
    let mark = |id: &str| json!({ "type": "mark_unread", "channelId": GENERAL, "messageId": id });

    hear(&mut world, ack("100"));
    assert!(!world.unread().is_unread(GENERAL));
    hear(&mut world, ack("50"));
    assert!(!world.unread().is_unread(GENERAL));

    hear(&mut world, mark("50"));
    assert!(world.unread().is_unread(GENERAL));
    hear(&mut world, mark("0"));
    assert_eq!(world.unread().read_until(GENERAL), None);
}

#[test]
fn what_a_deleted_message_counted_for_is_asked() {
    let mut world = world();
    let deleted =
        |id: &str| json!({ "type": "message_deleted", "messageId": id, "channelId": GENERAL });

    assert_eq!(hear(&mut world, deleted("99")), []);
    assert_eq!(
        hear(&mut world, deleted("100")),
        [Need::Counts(vec![GENERAL])]
    );
}

#[test]
fn an_edit_is_counted_again_only_if_it_can_change_a_mention() {
    let mut world = world();
    let edited = |text: &str| {
        json!({
            "type": "message_updated",
            "message": message(100, GENERAL, 2, json!({ "content": text })),
        })
    };

    assert_eq!(hear(&mut world, edited("hello")), []);
    assert_eq!(
        hear(&mut world, edited("hello <@1>")),
        [Need::Counts(vec![GENERAL])]
    );
}

#[test]
fn a_conversation_with_something_new_moves_up() {
    let mut world = world();
    let other = ConversationId::new(31);
    hear(
        &mut world,
        json!({ "type": "dm_channel_created", "dmChannel": conversation(other, Some(95)) }),
    );
    hear(
        &mut world,
        json!({ "type": "channel_unread_count", "counts": { "31": 1 } }),
    );
    let order = |world: &World, open| -> Vec<_> {
        world.conversations(open).iter().map(|it| it.id).collect()
    };
    assert_eq!(order(&world, None), [other, TALK]);

    hear(&mut world, direct(94, TALK, json!({})));

    assert_eq!(world.unread().messages(TALK), Some(1));
    assert_eq!(order(&world, None), [other, TALK], "both are unread");
    hear(
        &mut world,
        json!({ "type": "channel_ack", "channelId": other, "messageId": "95" }),
    );
    assert_eq!(order(&world, None), [TALK, other]);
    assert_eq!(order(&world, Some(TALK)), [other, TALK]);
}

#[test]
fn a_message_in_a_conversation_that_is_not_open_asks_for_the_list() {
    let mut world = world();
    let closed = ConversationId::new(32);

    assert_eq!(
        hear(&mut world, direct(200, closed, json!({}))),
        [Need::Conversations]
    );
    let list = serde_json::from_value(json!([conversation(closed, Some(200))])).unwrap();
    assert_eq!(
        world.conversations_loaded(list),
        [Need::Counts(vec![closed])]
    );
}

#[test]
fn a_call_that_was_missed_is_unread_and_a_pin_is_not() {
    let mut world = world();
    let notice =
        |id, content: &str| direct(id, TALK, json!({ "type": "system", "content": content }));

    hear(
        &mut world,
        notice(201, r#"{"event":"message_pinned","messageId":"5"}"#),
    );
    assert_eq!(world.unread().messages(TALK), Some(0));
    hear(
        &mut world,
        notice(202, r#"{"event":"call_history","status":"missed"}"#),
    );
    assert_eq!(world.unread().messages(TALK), Some(1));
}

#[test]
fn changes_during_the_loading_of_a_space_are_not_lost() {
    let mut world = world();
    let changed = json!({ "type": "space_access_changed", "spaceId": "10" });
    assert_eq!(hear(&mut world, changed), [Need::Space(SPACE)]);

    hear(
        &mut world,
        json!({ "type": "member_joined", "spaceId": "10", "member": member(3, &[]) }),
    );
    hear(
        &mut world,
        json!({ "type": "channel_deleted", "channelId": VOICE, "spaceId": "10" }),
    );
    // The answer was written before both.
    let new = ConversationId::new(25);
    let answer = space(&[
        channel(GENERAL, "text", 0, None),
        channel(VOICE, "voice", 1, None),
        channel(new, "text", 2, None),
    ]);
    let needs = world.space_loaded(serde_json::from_value(answer).unwrap());

    assert_eq!(needs, [Need::Counts(vec![new])]);
    let space = world.space(SPACE).unwrap();
    assert!(space.members.contains_key(&UserId::new(3)));
    assert!(!space.channels.contains_key(&VOICE));
}

#[test]
fn a_space_one_left_while_it_loaded_stays_away() {
    let mut world = world();
    hear(
        &mut world,
        json!({ "type": "space_access_changed", "spaceId": "10" }),
    );
    hear(
        &mut world,
        json!({ "type": "member_left", "spaceId": "10", "userId": "1" }),
    );

    assert_eq!(
        world.space_loaded(serde_json::from_value(space(&[])).unwrap()),
        []
    );
    assert!(world.space(SPACE).is_none());
    assert!(world.channel(GENERAL).is_none());
    assert!(!world.unread().is_unread(GENERAL));
}

#[test]
fn a_space_has_another_turn_after_every_change_to_it() {
    let mut world = world();
    let before = world.turn_of(SPACE);
    assert!(before.is_some());

    hear(
        &mut world,
        json!({ "type": "member_left", "spaceId": "10", "userId": "2" }),
    );

    assert!(world.turn_of(SPACE) > before);
}

#[test]
fn a_conversation_that_was_opened_is_there_at_once() {
    let mut world = world_of(&[], json!({}));
    let answer = || serde_json::from_value(conversation(TALK, None)).unwrap();

    assert_eq!(
        world.conversation_opened(answer()),
        [Need::Counts(vec![TALK])]
    );
    assert_eq!(world.conversation_opened(answer()), []);
    assert!(world.conversation(TALK).is_some());
}

#[test]
fn what_is_asked_about_a_stranger_does_not_change_a_friend() {
    let mut world = world();
    let met = |id| serde_json::from_value(with(user(id), json!({ "username": "asked" }))).unwrap();
    let before = world.person(BOB).cloned();

    world.person_met(met(2));
    world.person_met(met(9));

    assert_eq!(world.person(BOB).cloned(), before);
    assert_eq!(world.person(UserId::new(9)).unwrap().username, "asked");
}

#[test]
fn a_space_one_joins_is_loaded_once_and_then_there() {
    let mut world = world_of(&[], json!({}));
    let joined = json!({ "type": "member_joined", "spaceId": "10", "member": member(1, &[]) });
    assert_eq!(hear(&mut world, joined.clone()), [Need::Space(SPACE)]);
    assert_eq!(hear(&mut world, joined), []);
    assert!(world.space(SPACE).is_none());

    let answer = space(&[channel(GENERAL, "text", 0, None)]);
    let needs = world.space_loaded(serde_json::from_value(answer).unwrap());

    assert_eq!(needs, [Need::Counts(vec![GENERAL])]);
    assert!(world.space(SPACE).is_some());
}

#[test]
fn a_space_one_joined_and_left_while_it_loaded_stays_away() {
    let mut world = world_of(&[], json!({}));
    hear(
        &mut world,
        json!({ "type": "member_joined", "spaceId": "10", "member": member(1, &[]) }),
    );
    hear(
        &mut world,
        json!({ "type": "member_left", "spaceId": "10", "userId": "1" }),
    );

    world.space_loaded(serde_json::from_value(space(&[])).unwrap());

    assert!(world.space(SPACE).is_none());
}

#[test]
fn a_person_has_one_name_and_one_status_everywhere() {
    let mut world = world();

    hear(
        &mut world,
        json!({ "type": "presence_update", "userId": "2", "status": "dnd", "activities": [
            { "type": "playing", "name": "Chess" }
        ]}),
    );
    assert_eq!(world.person(BOB).unwrap().status, Status::Dnd);
    assert_eq!(world.activities(BOB).len(), 1);

    hear(
        &mut world,
        json!({ "type": "presence_update", "userId": "2", "status": "idle" }),
    );
    assert_eq!(world.activities(BOB).len(), 1, "they stay as they were");
}

#[test]
fn the_own_settings_stay_when_an_update_does_not_say_them() {
    let mut world = world();

    let needs = hear(
        &mut world,
        json!({ "type": "user_updated", "user": with(user(1), json!({ "displayName": "Me" })) }),
    );

    assert_eq!(needs, []);
    assert_eq!(world.me().display_name.as_deref(), Some("Me"));
    assert!(world.me().own.is_some());
}

#[test]
fn settings_changed_on_another_device_are_followed() {
    let mut world = world();
    let update = json!({
        "showActivity": false, "errorReports": true, "developerMode": true, "discoverable": false,
        "customStatus": "Reading", "status": "dnd",
    });

    hear(
        &mut world,
        json!({ "type": "user_updated", "user": with(user(1), update) }),
    );

    let me = world.me();
    let own = me.own.unwrap();
    assert!(own.developer_mode && !own.show_activity && !me.discoverable);
    assert_eq!(me.custom_status.as_deref(), Some("Reading"));
    assert_eq!(me.status, Status::Dnd);
}

#[test]
fn a_deleted_account_signs_out() {
    let mut world = world();
    let deleted = with(user(1), json!({ "isDeleted": true }));

    assert_eq!(
        hear(
            &mut world,
            json!({ "type": "user_updated", "user": deleted })
        ),
        [Need::SignOut]
    );
}

#[test]
fn whoever_is_moved_keeps_their_mute_but_not_their_camera() {
    let mut world = world();
    let to = ConversationId::new(22);

    hear(
        &mut world,
        json!({
            "type": "voice_roster_move", "spaceId": "10", "userId": "2", "oldChannelId": VOICE,
            "newChannelId": to, "channelElapsedSeconds": 5, "permissionMuted": true,
        }),
    );

    let calls = world.calls();
    assert!(calls.room(VOICE).is_none());
    assert_eq!(calls.room(to).unwrap().people, [BOB]);
    let status = calls.status(BOB).unwrap();
    assert!(status.is_muted && !status.is_camera_on);
    let restriction = calls.restriction(SPACE, BOB, to);
    assert!(restriction.space_muted && restriction.permission_muted);
}

#[test]
fn a_bot_is_muted_in_one_call_and_not_in_the_other() {
    let mut world = world();

    hear(
        &mut world,
        json!({
            "type": "voice_space_deafened", "userId": "7", "channelId": VOICE, "spaceId": "10",
            "deafened": true, "botSeat": true,
        }),
    );

    let calls = world.calls();
    assert!(
        calls
            .restriction(SPACE, UserId::new(7), VOICE)
            .space_deafened
    );
    assert!(
        !calls
            .restriction(SPACE, UserId::new(7), GENERAL)
            .space_deafened
    );
}

#[test]
fn a_call_rings_until_somebody_answers_with_this_account() {
    let mut world = world();
    let accepted = |by: &str| json!({ "type": "dm_call_accepted", "dmChannelId": TALK, "answeredByUserId": by });
    hear(
        &mut world,
        json!({
            "type": "dm_call_incoming", "dmChannelId": TALK, "callerId": "2", "callerName": "Bob",
        }),
    );
    assert_eq!(world.calls().ringing().unwrap().caller_id, BOB);

    hear(&mut world, accepted("2"));
    assert!(world.calls().ringing().is_some());
    hear(&mut world, accepted("1"));
    assert!(world.calls().ringing().is_none());
}

#[test]
fn an_older_layout_does_not_replace_a_newer_one() {
    let mut world = world();
    let layout = |id: &str, at: i64| {
        json!({
            "type": "space_layout_updated", "layout": [{ "t": "s", "id": id }], "folders": [], "updatedAt": at,
        })
    };

    hear(&mut world, layout("10", 5));
    hear(&mut world, layout("11", 4));

    assert_eq!(world.sidebar().layout.as_ref().unwrap()[0]["id"], "10");
}

/// A world with these empty spaces, and what else `ready` says.
pub(super) fn world_of(spaces: &[&str], fields: Value) -> World {
    let spaces: Vec<_> = spaces
        .iter()
        .map(|id| with(space(&[]), json!({ "id": id })))
        .collect();
    let ready = json!({
        "user": with(user(1), json!({ "showActivity": true, "errorReports": true, "developerMode": true })),
        "spaces": spaces, "dmChannels": [], "folders": [], "spaceLayout": null, "sidebarDms": [],
        "readStates": [], "unreadCounts": {}, "unreadMentionCounts": {}, "voiceStates": {},
        "voiceChannelElapsedSeconds": {}, "voiceUserStates": {}, "spaceVoiceStates": {},
        "activeCalls": [], "userActivities": {}, "supportsPoke": true, "supportsGames": true,
        "supportsSendKeys": true,
    });
    World::new(serde_json::from_value(with(ready, fields)).unwrap(), NOW)
}

/// A world with one space.
pub(super) fn with_space(fields: Value) -> World {
    world_of(&[], json!({ "spaces": [with(space(&[]), fields)] }))
}

pub(super) fn folder(id: &str, spaces: &[&str]) -> Value {
    json!({
        "id": id, "userId": "1", "name": null, "color": null, "position": 0, "spaceIds": spaces,
    })
}

/// `10` for a space and `[10, 11]` for a folder.
pub(super) fn rail(world: &World) -> Vec<String> {
    let entries = world.rail().into_iter();
    entries
        .map(|entry| match entry {
            rail::Entry::Space(space) => space.space.id.to_string(),
            rail::Entry::Folder(_, spaces) => {
                format!(
                    "{:?}",
                    spaces
                        .iter()
                        .map(|it| it.space.id.get())
                        .collect::<Vec<_>>()
                )
            }
        })
        .collect()
}

#[test]
fn spaces_are_where_somebody_put_them() {
    let world = world_of(
        &["10", "11", "12", "13"],
        json!({
            "spaceLayout": [{ "t": "s", "id": "13" }, { "t": "f", "id": "50" }],
            "folders": [folder("50", &["12", "10"])],
        }),
    );

    assert_eq!(rail(&world), ["13", "[12, 10]", "11"]);
}

#[test]
fn what_is_gone_leaves_no_gap_in_the_sidebar() {
    let world = world_of(
        &["10"],
        json!({
            "spaceLayout": [
                { "t": "s", "id": "99" }, { "t": "f", "id": "50" }, { "t": "f", "id": "51" },
                { "t": "?", "id": "10" }, { "t": "s" }, { "t": "s", "id": "10" },
                { "t": "s", "id": "10" },
            ],
            "folders": [folder("50", &["98", "99"])],
        }),
    );

    assert_eq!(rail(&world), ["10"]);
}

#[test]
fn a_conversation_is_in_the_sidebar_if_it_is_kept_or_unread() {
    let ids = |world: &World, open| -> Vec<u64> {
        let conversations = world.rail_conversations(open).into_iter();
        conversations.map(|it| it.id.get()).collect()
    };
    let world = world_of(
        &[],
        json!({
            "dmChannels": [
                conversation(TALK, Some(90)), conversation(ConversationId::new(31), Some(91)),
                conversation(ConversationId::new(32), Some(92)),
            ],
            "sidebarDms": ["31", "77"],
            "readStates": [
                { "channelId": "31", "lastReadMessageId": "91" },
                { "channelId": "32", "lastReadMessageId": "92" },
                { "channelId": TALK, "lastReadMessageId": "89" },
            ],
        }),
    );

    assert_eq!(ids(&world, None), [31, 30]);
}

#[test]
fn a_space_tells_of_what_is_in_its_channels() {
    let mut world = world();
    hear(&mut world, posted(101, 2, json!({ "content": "hey <@1>" })));

    let space = world.space(SPACE).unwrap();
    assert!(world.is_space_unread(space));
    assert!(world.is_space_in_call(space));
    assert_eq!(world.space_mentions(space), 1);
}

#[test]
fn a_call_began_when_the_server_says_so() {
    let mut world = world();
    let since = |world: &World, id| world.calls().room(id).unwrap().since_ms;
    assert_eq!(since(&world, VOICE), NOW - 60_000);

    world.set_time(NOW + 5_000);
    let join = |id: ConversationId, seconds: Value| {
        let joined = json!({
            "type": "voice_state_update", "channelId": id, "userId": "1", "action": "join",
        });
        with(joined, seconds)
    };
    hear(
        &mut world,
        join(VOICE, json!({ "channelElapsedSeconds": 66 })),
    );
    hear(&mut world, join(TALK, json!({})));

    assert_eq!(since(&world, VOICE), NOW - 61_000);
    assert_eq!(since(&world, TALK), NOW + 5_000);
}

#[test]
fn the_own_move_is_seen_before_the_server_says_it() {
    let mut world = world();
    let seats = |world: &World| world.calls().seat_of(ME).collect::<Vec<_>>();

    world.seat_moved(None, Some(VOICE));
    assert_eq!(seats(&world), [VOICE]);
    assert_eq!(world.calls().room(VOICE).unwrap().people, [BOB, ME]);

    world.seat_moved(Some(VOICE), Some(TALK));
    assert_eq!(seats(&world), [TALK]);

    world.seat_moved(Some(TALK), None);
    assert_eq!(seats(&world), []);
    assert!(world.calls().room(TALK).is_none());
}

#[test]
fn a_ring_that_was_answered_here_is_over_at_once() {
    let mut world = world();
    let ring = json!({
        "type": "dm_call_incoming", "dmChannelId": TALK, "callerId": BOB, "callerName": "bob",
    });
    hear(&mut world, ring);

    world.ring_ended(VOICE);
    assert!(world.calls().ringing().is_some());
    world.ring_ended(TALK);
    assert!(world.calls().ringing().is_none());
}

#[test]
fn the_list_shows_the_last_message_as_it_is_now() {
    let mut world = world();
    let shown = |world: &World| {
        let conversation = world.conversation(TALK).unwrap();
        conversation.last_message.clone().unwrap().content.unwrap()
    };
    let edited = |id, content: &str| {
        let mut event = direct(id, TALK, json!({ "content": content }));
        event["type"] = json!("dm_message_updated");
        event
    };
    let deleted =
        |id: &str| json!({ "type": "dm_message_deleted", "messageId": id, "dmChannelId": TALK });
    hear(&mut world, direct(201, TALK, json!({})));
    hear(
        &mut world,
        direct(202, TALK, json!({ "content": "calling" })),
    );

    hear(&mut world, edited(202, "over"));
    assert_eq!(shown(&world), "over");
    hear(&mut world, edited(201, "older"));
    assert_eq!(shown(&world), "over");

    let needs = hear(&mut world, deleted("202"));
    assert!(needs.contains(&Need::Conversations));
    let needs = hear(&mut world, deleted("201"));
    assert!(!needs.contains(&Need::Conversations));
}
