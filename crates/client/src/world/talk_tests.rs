//! Reading and writing in a conversation, through the world.

use rstest::rstest;
use serde_json::json;
use veyvox_domain::ids::{ItemId, MessageId};

use super::{
    history::{Loading, PAGE, Window},
    outbox::{Delivery, Enclosed, Outgoing, Sending, UploadId},
    tests::{BOB, GENERAL, ME, NOW, TALK, direct, hear, message, posted, world},
    *,
};
use crate::api::{Failure, Refusal};

fn id(id: u64) -> MessageId {
    MessageId::new(id)
}

/// Messages with these ids in the first channel, from Bob.
fn page(ids: impl IntoIterator<Item = u64>) -> Vec<Message> {
    ids.into_iter()
        .map(|id| serde_json::from_value(message(id, GENERAL, 2, json!({}))).unwrap())
        .collect()
}

fn shown(world: &World) -> Vec<u64> {
    let history = world.history(GENERAL).unwrap();
    history.messages().iter().map(|it| it.id.get()).collect()
}

/// A world where the channel was opened and these are its newest messages.
fn opened(ids: impl IntoIterator<Item = u64>) -> World {
    let mut world = world();
    let needs = world.look(GENERAL, Window::Newest);
    assert_eq!(needs.len(), 1);
    world.messages_loaded(GENERAL, Window::Newest, Some(page(ids)));
    world
}

/// A world where a message far back was looked at, with full pages on both sides.
fn detached() -> World {
    let mut world = opened([1000]);
    world.look(GENERAL, Window::Around(id(500)));
    let half = PAGE as u64 / 2;
    let around = page(500 - half..=500 + half);
    world.messages_loaded(GENERAL, Window::Around(id(500)), Some(around));
    world
}

fn write(world: &mut World, client_id: &str, content: &str) -> Vec<Need> {
    let place = (Kind::Channel, GENERAL);
    let mut message = Outgoing::new(place, content.into(), None, NOW);
    message.client_id = client_id.into();
    world.send(message)
}

/// The messages that are to be sent now.
fn sending(needs: &[Need]) -> Vec<&str> {
    needs
        .iter()
        .filter_map(|need| match need {
            Need::Send(delivery) => Some(delivery.message.client_id.as_str()),
            Need::Messages { .. } => None,
            other => panic!("{other:?}"),
        })
        .collect()
}

fn refused(status: u16, retry_after: Option<u64>) -> Failure {
    Failure::Refused(Refusal {
        status,
        code: None,
        details: BTreeMap::new(),
        retry_after,
    })
}

#[test]
fn a_conversation_is_asked_for_once() {
    let mut world = world();
    assert_eq!(
        world.look(TALK, Window::Newest),
        [Need::Messages {
            kind: Kind::Direct,
            id: TALK,
            window: Window::Newest
        }]
    );
    assert_eq!(world.look(TALK, Window::Newest), []);
    assert_eq!(world.look(ConversationId::new(999), Window::Newest), []);
}

#[test]
fn a_short_page_is_everything_there_is() {
    let world = opened([1, 2]);
    let history = world.history(GENERAL).unwrap();
    assert!(!history.has_older());
    assert!(history.is_present());
    assert_eq!(history.loading(), Loading::Idle);
}

#[test]
fn older_messages_come_before_what_is_there() {
    let full = 101..101 + PAGE as u64;
    let mut world = opened(full.clone());
    assert!(world.history(GENERAL).unwrap().has_older());

    let before = Window::Before(id(101));
    assert_eq!(world.look(GENERAL, before).len(), 1);
    world.messages_loaded(GENERAL, before, Some(page([99, 100])));

    assert_eq!(
        shown(&world),
        [99, 100].into_iter().chain(full).collect::<Vec<_>>()
    );
    assert!(!world.history(GENERAL).unwrap().has_older());
    assert_eq!(world.look(GENERAL, Window::Before(id(99))), []);
}

#[test]
fn an_answer_for_messages_that_were_replaced_is_dropped() {
    let mut world = opened(101..101 + PAGE as u64);
    let before = Window::Before(id(101));
    world.look(GENERAL, before);
    world.look(GENERAL, Window::Around(id(50)));
    world.messages_loaded(GENERAL, before, Some(page([99, 100])));
    assert_eq!(shown(&world).first(), Some(&101));
}

#[test]
fn a_question_without_an_answer_can_be_asked_again() {
    let mut world = world();
    world.look(GENERAL, Window::Newest);
    world.messages_loaded(GENERAL, Window::Newest, None);
    assert_eq!(world.history(GENERAL).unwrap().loading(), Loading::Failed);
    assert_eq!(world.look(GENERAL, Window::Newest).len(), 1);
}

#[test]
fn what_arrives_while_the_page_is_on_its_way_is_not_lost() {
    let mut world = world();
    world.look(GENERAL, Window::Newest);
    hear(&mut world, posted(3, 2, json!({})));
    hear(&mut world, posted(4, 2, json!({})));
    world.messages_loaded(GENERAL, Window::Newest, Some(page([1, 2, 3])));
    assert_eq!(shown(&world), [1, 2, 3, 4]);
}

#[test]
fn what_changes_while_the_page_is_on_its_way_is_not_undone() {
    let mut world = world();
    world.look(GENERAL, Window::Newest);
    let edited = message(1, GENERAL, 2, json!({ "content": "new", "editedAt": 5 }));
    hear(
        &mut world,
        json!({ "type": "message_updated", "message": edited }),
    );
    hear(
        &mut world,
        json!({ "type": "message_deleted", "messageId": "2", "channelId": GENERAL }),
    );
    world.messages_loaded(GENERAL, Window::Newest, Some(page([1, 2, 3])));

    assert_eq!(shown(&world), [1, 3]);
    let first = world.history(GENERAL).unwrap().message(id(1)).unwrap();
    assert_eq!(first.content.as_deref(), Some("new"));
}

#[test]
fn a_window_away_from_the_present_holds_new_messages_back() {
    let mut world = detached();
    hear(&mut world, posted(1001, 2, json!({})));
    assert_eq!(shown(&world).last(), Some(&525));
    assert!(!world.history(GENERAL).unwrap().is_present());
    assert!(world.read(GENERAL).is_none());

    let after = Window::After(id(525));
    assert_eq!(world.look(GENERAL, after).len(), 1);
    world.messages_loaded(GENERAL, after, Some(page([526, 1000])));
    assert!(world.history(GENERAL).unwrap().is_present());
    assert_eq!(shown(&world)[51..], [526, 1000, 1001]);
}

#[test]
fn a_long_conversation_drops_its_oldest_messages() {
    let mut world = opened([1]);
    for id in 2..=201 {
        hear(&mut world, posted(id, 2, json!({})));
    }
    assert_eq!(shown(&world).len(), 200);
    assert_eq!(shown(&world)[0], 2);
    assert!(world.history(GENERAL).unwrap().has_older());
}

#[test]
fn reactions_are_counted_once_per_person_and_emoji() {
    let mut world = opened([1]);
    let reaction = json!({
        "id": "7", "messageId": "1", "userId": "2", "emoji": "👍", "createdAt": 0,
    });
    let event = json!({ "type": "reaction_added", "messageId": "1", "reaction": reaction });
    hear(&mut world, event.clone());
    hear(&mut world, event);
    let count = |world: &World| {
        world.history(GENERAL).unwrap().messages()[0]
            .reactions
            .len()
    };
    assert_eq!(count(&world), 1);

    hear(
        &mut world,
        json!({ "type": "reaction_removed", "messageId": "1", "userId": "2", "emoji": "👍" }),
    );
    assert_eq!(count(&world), 0);
}

#[test]
fn an_answer_shows_that_its_question_is_gone() {
    let mut world = opened([1]);
    let quoted = message(1, GENERAL, 2, json!({}));
    hear(
        &mut world,
        posted(2, 2, json!({ "replyToId": "1", "replyTo": quoted })),
    );
    hear(
        &mut world,
        json!({ "type": "message_deleted", "messageId": "1", "channelId": GENERAL }),
    );
    let answer = world.history(GENERAL).unwrap().message(id(2)).unwrap();
    assert_eq!(answer.reply_to, Some(None));
}

#[test]
fn only_what_changed_is_different() {
    let mut world = opened([1, 2]);
    let before = world.history(GENERAL).unwrap().messages().to_vec();
    let edited = message(2, GENERAL, 2, json!({ "content": "new" }));
    hear(
        &mut world,
        json!({ "type": "message_updated", "message": edited }),
    );
    let after = world.history(GENERAL).unwrap().messages();
    assert_eq!(before[0], after[0]);
    assert_ne!(before[1], after[1]);
}

#[test]
fn messages_are_sent_one_after_the_other() {
    let mut world = opened([1]);
    assert_eq!(sending(&write(&mut world, "a", "one")), ["a"]);
    assert_eq!(write(&mut world, "b", "two"), []);

    let sent = page([5]).remove(0);
    assert_eq!(sending(&world.message_sent("a", Ok(sent))), ["b"]);
    assert_eq!(shown(&world), [1, 5]);
    assert_eq!(world.outgoing(GENERAL).count(), 1);
}

#[rstest]
#[case(Failure::Unreachable, 0, true)]
#[case(refused(429, Some(9)), 0, true)]
#[case(refused(403, None), 0, false)]
#[case(Failure::Unreachable, 20 * 60 * 1000, false)]
fn what_can_work_later_is_sent_again(
    #[case] failure: Failure,
    #[case] later: i64,
    #[case] is_repeated: bool,
) {
    let mut world = opened([1]);
    write(&mut world, "a", "one");
    world.set_time(NOW + later);
    let needs = world.message_sent("a", Err(failure.clone()));
    let state = world.outgoing(GENERAL).next().unwrap().state.clone();
    if is_repeated {
        assert_eq!(sending(&needs), ["a"]);
        assert_eq!(state, Sending::Asked);
    } else {
        assert_eq!(needs, []);
        assert_eq!(state, Sending::Failed(failure));
        assert_eq!(sending(&world.send_again("a")), ["a"]);
        assert_eq!(world.discard("a"), []);
        assert_eq!(world.outgoing(GENERAL).count(), 0);
    }
}

#[test]
fn a_server_that_wants_to_be_left_alone_is() {
    let mut world = opened([1]);
    write(&mut world, "a", "one");
    let needs = world.message_sent("a", Err(refused(429, Some(9))));
    let [Need::Send(delivery)] = needs.as_slice() else {
        panic!("{needs:?}");
    };
    let Delivery { after, .. } = **delivery;
    assert_eq!(after.as_secs(), 9);
}

#[test]
fn an_own_message_that_arrives_before_its_answer_is_there_once() {
    let mut world = opened([1]);
    write(&mut world, "a", " one ");
    hear(&mut world, posted(5, 1, json!({ "content": "one" })));
    assert_eq!(world.outgoing(GENERAL).count(), 0);

    let sent = page([5]).remove(0);
    world.message_sent("a", Ok(sent));
    assert_eq!(shown(&world), [1, 5]);
}

#[test]
fn a_new_session_sends_what_the_last_one_did_not() {
    let mut before = opened([1]);
    write(&mut before, "a", "one");
    write(&mut before, "b", "two");
    let mut world = world();
    assert_eq!(sending(&world.follow(before)), ["a"]);
    assert_eq!(world.outgoing(GENERAL).count(), 2);
}

#[test]
fn what_was_read_is_said_again_until_the_server_confirms_it() {
    let resumed = || json!({ "type": "resumed" });
    let ack = |id: &str| json!({ "type": "channel_ack", "channelId": GENERAL, "messageId": id });
    let mut before = opened([99, 100]);
    let said = before.read(GENERAL).unwrap();

    assert_eq!(hear(&mut before, resumed()), [Need::Say(said.clone())]);

    let mut world = world();
    assert!(world.unread().is_unread(GENERAL));
    assert!(world.follow(before).contains(&Need::Say(said)));
    assert!(!world.unread().is_unread(GENERAL));

    hear(&mut world, ack("100"));
    assert_eq!(hear(&mut world, resumed()), []);
}

#[test]
fn what_was_marked_as_unread_stays_so_in_a_new_session() {
    let mut before = opened([99, 100]);
    before.read(GENERAL).unwrap();
    let said = before.mark_unread(GENERAL, None);

    let mut world = world();
    assert!(world.follow(before).contains(&Need::Say(said)));
    assert!(world.unread().is_unread(GENERAL));
}

#[test]
fn reading_to_the_end_is_told_once() {
    let mut world = opened([99, 100]);
    assert!(world.unread().is_unread(GENERAL));
    assert_eq!(
        serde_json::to_value(world.read(GENERAL)).unwrap(),
        json!({ "type": "channel_ack", "channelId": GENERAL, "messageId": "100" })
    );
    assert!(!world.unread().is_unread(GENERAL));
    assert!(world.read(GENERAL).is_none());
}

#[test]
fn somebody_writes_until_their_message_arrives_or_they_are_quiet() {
    let mut world = world();
    let typing = json!({
        "type": "dm_typing", "dmChannelId": TALK, "userId": BOB, "username": "bob",
    });
    hear(&mut world, typing.clone());
    let who = |world: &World| world.typists(TALK).map(|it| it.user_id).collect::<Vec<_>>();
    assert_eq!(who(&world), [BOB]);
    hear(&mut world, direct(91, TALK, json!({})));
    assert_eq!(who(&world), []);

    hear(&mut world, typing);
    world.set_time(NOW + 5000);
    assert_eq!(who(&world), []);
    let me = json!({ "type": "typing", "channelId": GENERAL, "userId": ME, "username": "me" });
    hear(&mut world, me);
    assert_eq!(world.typists(GENERAL).count(), 0);
}

#[test]
fn a_new_session_shows_what_was_open_until_it_knows_better() {
    let mut before = opened([1, 2]);
    before.look(TALK, Window::Newest);
    before.look(GENERAL, Window::Newest);

    let mut world = world();
    let needs = world.follow(before);
    assert_eq!(
        needs,
        [Need::Messages {
            kind: Kind::Channel,
            id: GENERAL,
            window: Window::Newest
        }]
    );
    assert_eq!(shown(&world), [1, 2]);
    assert!(world.history(TALK).is_none());

    world.messages_loaded(GENERAL, Window::Newest, Some(page([1, 3])));
    assert_eq!(shown(&world), [1, 3]);
}

#[test]
fn a_new_session_keeps_what_somebody_came_back_to() {
    let mut before = opened([1, 2]);
    before.look(TALK, Window::Newest);
    // Everything of it is there, so nothing is asked.
    before.come_to(GENERAL);

    let mut world = world();
    let needs = world.follow(before);
    assert!(matches!(needs[..], [Need::Messages { id: GENERAL, .. }]));
    assert_eq!(shown(&world), [1, 2]);
}

#[test]
fn what_was_read_does_not_have_to_be_read_again() {
    let mut world = opened([99, 100]);
    world.read(GENERAL);
    assert!(world.is_read(GENERAL));

    hear(&mut world, posted(101, 2, json!({})));
    assert!(!world.is_read(GENERAL));
}

/// Sends a message with files that are not there yet.
fn write_with_files(world: &mut World, client_id: &str, uploads: &[UploadId]) -> Vec<Need> {
    let files = uploads
        .iter()
        .map(|&upload| Enclosed { upload, item: None });
    let place = (Kind::Channel, GENERAL);
    let message = Outgoing::new(place, "look".into(), None, NOW);
    let mut message = message.with_files(files.collect());
    message.client_id = client_id.into();
    world.send(message)
}

fn states(world: &World) -> Vec<Sending> {
    let outgoing = world.outgoing(GENERAL);
    outgoing.map(|message| message.state.clone()).collect()
}

#[test]
fn a_message_waits_for_all_of_its_files() {
    let mut world = opened([1]);
    let uploads = [UploadId::random(), UploadId::random()];

    assert_eq!(write_with_files(&mut world, "a", &uploads), []);
    assert_eq!(world.uploaded(uploads[1], ItemId::new(8)), []);
    assert_eq!(states(&world), [Sending::Uploading]);
    let needs = world.uploaded(uploads[0], ItemId::new(7));

    let [Need::Send(delivery)] = &needs[..] else {
        panic!("{needs:?}");
    };
    let items = delivery.message.items().unwrap();
    assert_eq!(items, [ItemId::new(7), ItemId::new(8)]);
}

#[test]
fn a_message_that_waits_for_its_files_holds_up_no_other() {
    let mut world = opened([1]);
    write_with_files(&mut world, "a", &[UploadId::random()]);
    assert_eq!(sending(&write(&mut world, "b", "hi")), ["b"]);
}

#[test]
fn a_file_of_no_message_changes_nothing() {
    let mut world = opened([1]);
    assert_eq!(world.uploaded(UploadId::random(), ItemId::new(7)), []);
}

/// The messages of a world, written down and read again by another at this time.
fn reopened(world: &World, now_ms: i64) -> (World, Vec<Need>) {
    let written = serde_json::to_string(&world.unsent()).unwrap();
    let mut next = opened([1]);
    next.set_time(now_ms);
    let needs = next.send_unsent(serde_json::from_str(&written).unwrap());
    (next, needs)
}

#[test]
fn messages_that_were_written_down_are_sent_next_time() {
    let mut world = opened([1]);
    write(&mut world, "a", "one");
    write(&mut world, "b", "two");
    let upload = UploadId::random();
    write_with_files(&mut world, "c", &[upload]);

    let (mut world, needs) = reopened(&world, NOW + 1);
    assert_eq!(sending(&needs), ["a"]);
    assert_eq!(
        states(&world),
        [Sending::Asked, Sending::Waiting, Sending::Uploading]
    );

    assert_eq!(world.uploaded(upload, ItemId::new(7)), []);
    assert_eq!(states(&world)[2], Sending::Waiting);
    // They are the same messages, not more of them.
    assert_eq!(world.send_unsent(world.unsent()), []);
    assert_eq!(world.outgoing(GENERAL).count(), 3);
}

#[test]
fn an_old_message_is_only_sent_if_its_writer_says_so() {
    let mut world = opened([1]);
    write(&mut world, "a", "yesterday");

    let (mut world, needs) = reopened(&world, NOW + 24 * 60 * 60 * 1000);

    assert_eq!(needs, []);
    assert_eq!(states(&world), [Sending::Failed(Failure::Unreachable)]);
    assert_eq!(sending(&world.send_again("a")), ["a"]);
}

#[test]
fn who_answers_from_outside_has_read_what_they_answer() {
    let mut world = world();
    assert!(world.unread().is_unread(GENERAL));

    let needs = world.answer(GENERAL, id(100), " yes ", NOW);
    let [Need::Send(delivery), Need::Say(read)] = &needs[..] else {
        panic!("{needs:?}");
    };
    assert_eq!(delivery.message.content, "yes");
    assert_eq!(
        serde_json::to_value(read).unwrap(),
        json!({ "type": "channel_ack", "channelId": GENERAL, "messageId": "100" })
    );
    assert!(!world.unread().is_unread(GENERAL));
}

#[test]
fn an_empty_answer_changes_nothing() {
    let mut world = world();
    assert_eq!(world.answer(GENERAL, id(100), "  ", NOW), []);
    assert!(world.unread().is_unread(GENERAL));
}
