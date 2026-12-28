//! Finding messages in channels and direct conversations.

use rstest::rstest;
use serde_json::{Value, json};

use crate::{
    common::{Person, TestServer},
    dms::{change, group, open, three},
};

/// A space of Alice with Bob in it: its id and its text channel.
async fn space_of(server: &TestServer, alice: &Person, bob: &Person) -> (String, String) {
    let space = alice
        .post("/api/spaces", &json!({ "name": "Home" }))
        .await
        .ok();
    let id = space["id"].as_str().unwrap().to_owned();
    server.join(bob, &id).await;

    let space = alice.get(&format!("/api/spaces/{id}")).await.ok();
    let channels = space["channels"].as_array().unwrap();
    let text = channels.iter().find(|one| one["type"] == "text").unwrap();
    (id, text["id"].as_str().unwrap().to_owned())
}

/// Stores messages of somebody, with ids from 1 and sent on days from 1970-01-02.
async fn write(server: &TestServer, conversation: &str, author: &Person, texts: &[&str]) {
    const DAY: usize = 24 * 60 * 60 * 1000;
    let rows = texts.iter().enumerate().map(|(index, text)| {
        let id = index + 1;
        format!(
            "INSERT INTO messages (id, conversation_id, user_id, content, created_at) \
             VALUES ({id}, {conversation}, {}, '{text}', {});",
            author.id,
            id * DAY
        )
    });
    change(server, rows.collect()).await;
}

fn texts(messages: &Value) -> Vec<&str> {
    let messages = messages.as_array().unwrap().iter();
    messages
        .map(|one| one["content"].as_str().unwrap())
        .collect()
}

const STICKER: &str = "sticker:https://example.com/api/stickers/assets/00ff.webp";

#[rstest]
#[case::a_part_of_the_text("q=ELL", &["yellow 100%", "Hello"])]
#[case::a_text_as_it_is("q=0%25", &["yellow 100%"])]
#[case::two_words("q=%20see%20https%20", &["see https://example.com"])]
#[case::a_sticker_is_no_text("q=stickers", &[])]
#[case::a_link("has=link", &["see https://example.com"])]
#[case::a_file("has=file", &["Hello", "one"])]
#[case::a_picture("has=image", &["Hello"])]
#[case::before("before=1970-01-04", &["Hello", "one"])]
#[case::after("after=1970-01-04", &[STICKER, "see https://example.com"])]
#[case::between("after=1970-01-02&before=1970-01-04", &["Hello"])]
#[case::nothing_in_particular("before=soon&limit=2", &[STICKER, "see https://example.com"])]
#[case::everything_together("q=e&has=file&from=BOB", &["Hello", "one"])]
#[case::of_nobody("from=nobody", &[])]
#[case::of_somebody_else("from=alice", &[])]
#[case::the_next_page("offset=3&limit=1", &["Hello"])]
#[tokio::test]
async fn messages_are_found_by_what_is_known_of_them(
    #[case] query: &str,
    #[case] expected: &[&str],
) {
    let server = TestServer::start().await;
    let (alice, bob, _) = three(&server).await;
    let (_, channel) = space_of(&server, &alice, &bob).await;
    let dm = open(&alice, &bob).await;
    let messages = [
        "one",
        "Hello",
        "yellow 100%",
        "see https://example.com",
        STICKER,
    ];
    let file = |id: u8, kind: &str| {
        format!(
            "INSERT INTO attachments (id, message_id, filename, original_name, mimetype, size, created_at) \
             VALUES ({id}, {id}, 'f{id}', 'f', '{kind}', 9, 0);"
        )
    };

    for (path, conversation) in [
        (format!("/api/channels/{channel}/search"), &channel),
        (format!("/api/dm/{dm}/search"), &dm),
    ] {
        change(&server, "DELETE FROM messages".to_owned()).await;
        write(&server, conversation, &bob, &messages).await;
        change(&server, file(1, "text/plain") + &file(2, "image/png")).await;

        let found = alice.get(&format!("{path}?{query}")).await.ok();

        assert_eq!(texts(&found["results"]), expected, "{path}");
    }
}

#[tokio::test]
async fn a_search_counts_all_and_answers_with_a_page_of_whole_messages() {
    let server = TestServer::start().await;
    let (alice, bob, _) = three(&server).await;
    let dm = open(&alice, &bob).await;
    write(&server, &dm, &bob, &["yes"; 60]).await;
    let search = async |query: &str| {
        let found = alice
            .get(&format!("/api/dm/{dm}/search?q=yes{query}"))
            .await;
        let found = found.ok();
        let count = found["results"].as_array().unwrap().len();
        (count, found["totalCount"].clone())
    };

    assert_eq!(search("").await, (25, json!(60)));
    assert_eq!(search("&limit=1000").await, (50, json!(60)));
    assert_eq!(search("&offset=50").await, (10, json!(60)));
    assert_eq!(search("&offset=-1&limit=0").await, (1, json!(60)));
    let found = alice.get(&format!("/api/dm/{dm}/search")).await.ok();
    assert_eq!(found["results"][0]["user"]["username"], "bob");
    assert_eq!(found["results"][0]["id"], "60");
}

#[tokio::test]
async fn nobody_finds_what_they_may_not_read() {
    let server = TestServer::start().await;
    let (alice, bob, carol) = three(&server).await;
    let (space, channel) = space_of(&server, &alice, &bob).await;
    write(&server, &channel, &alice, &["secret"]).await;
    let paths = [
        format!("/api/channels/{channel}/search?q=secret"),
        format!("/api/channels/{channel}/messages/around?messageId=1"),
    ];

    for path in &paths {
        bob.get(path).await.ok();
        assert_eq!(
            carol.get(path).await.refusal(),
            (403, "missing_permission".to_owned())
        );
    }

    // First without the past of the channel, then without the channel.
    for denied in ["READ_MESSAGE_HISTORY", "VIEW_CHANNEL"] {
        let bits = veyvox_domain::permissions::Permissions::from_name(denied).unwrap();
        let sql = format!(
            "INSERT OR REPLACE INTO channel_overrides (channel_id, target_type, target_id, deny) \
             VALUES ({channel}, 'role', {space}, {})",
            bits.bits()
        );
        change(&server, sql).await;
        let (app, id) = (server.app.clone(), space.parse().unwrap());
        let refresh = server
            .app
            .store
            .write(move |write| app.facts.refresh_space(write, id));
        refresh.await.unwrap();

        for path in &paths {
            assert_eq!(
                bob.get(path).await.refusal(),
                (403, "missing_permission".to_owned()),
                "{denied}"
            );
            alice.get(path).await.ok();
        }
    }
    assert_eq!(
        bob.get("/api/channels/1/search?q=secret").await.refusal(),
        (404, "channel_not_found".to_owned())
    );
}

#[tokio::test]
async fn whoever_left_a_group_finds_nothing_in_it_any_more() {
    let server = TestServer::start().await;
    let (alice, bob, carol) = three(&server).await;
    let id = group(&server, &alice, &[&bob, &carol]).await;
    let message = alice
        .post(
            &format!("/api/dm/{id}/messages"),
            &json!({ "content": "secret" }),
        )
        .await
        .ok();
    let paths = [
        format!("/api/dm/{id}/search?q=secret"),
        format!(
            "/api/dm/{id}/messages/around?messageId={}",
            message["id"].as_str().unwrap()
        ),
        // A direct conversation is no channel, whatever one may do in channels.
        format!("/api/channels/{id}/search?q=secret"),
    ];

    assert_eq!(bob.get(&paths[0]).await.ok()["totalCount"], 1);
    bob.get(&paths[1]).await.ok();
    assert_eq!(alice.get(&paths[2]).await.refusal().1, "channel_not_found");
    bob.delete(&format!("/api/dm/{id}/members")).await.ok();

    for path in &paths[..2] {
        assert_eq!(
            bob.get(path).await.refusal(),
            (403, "not_dm_member".to_owned())
        );
    }
}

#[tokio::test]
async fn what_the_server_wrote_is_not_found_in_channels_and_pins_nowhere() {
    let server = TestServer::start().await;
    let (alice, bob, _) = three(&server).await;
    let (_, channel) = space_of(&server, &alice, &bob).await;
    let dm = open(&alice, &bob).await;
    let system = |id: u8, conversation: &str| {
        format!(
            "INSERT INTO messages (id, conversation_id, user_id, type, content, created_at) \
             VALUES ({id}, {conversation}, {}, 'system', '{{\"event\":\"x\"}}', 0);",
            alice.id
        )
    };
    let notice = "INSERT INTO dm_pin_notices VALUES (3)";
    change(
        &server,
        system(1, &channel) + &system(2, &dm) + &system(3, &dm) + notice,
    )
    .await;

    let in_channel = alice
        .get(&format!("/api/channels/{channel}/search?q=event"))
        .await
        .ok();
    let in_dm = alice
        .get(&format!("/api/dm/{dm}/search?q=event"))
        .await
        .ok();

    assert_eq!(in_channel["totalCount"], 0);
    assert_eq!(in_dm["totalCount"], 1);
    assert_eq!(in_dm["results"][0]["id"], "2");
}

#[tokio::test]
async fn a_message_is_shown_with_those_around_it() {
    let server = TestServer::start().await;
    let (alice, bob, _) = three(&server).await;
    let (_, channel) = space_of(&server, &alice, &bob).await;
    let dm = open(&alice, &bob).await;
    write(&server, &channel, &bob, &["1", "2", "3", "4", "5", "6"]).await;
    let path = format!("/api/channels/{channel}/messages/around");
    let around = async |query: &str| {
        let answer = alice.get(&format!("{path}?{query}")).await.ok();
        texts(&answer).concat()
    };

    assert_eq!(around("messageId=3&limit=4").await, "12345");
    assert_eq!(around("messageId=3&limit=1").await, "3");
    assert_eq!(around("messageId=6&limit=2").await, "56");
    assert_eq!(around("messageId=1").await, "123456");
    let refusals = [
        (path.clone(), 400, "validation_failed"),
        (format!("{path}?messageId=7"), 404, "message_not_found"),
        (
            format!("/api/dm/{dm}/messages/around?messageId=3"),
            404,
            "message_not_found",
        ),
    ];
    for (path, status, code) in refusals {
        assert_eq!(alice.get(&path).await.refusal(), (status, code.to_owned()));
    }
}
