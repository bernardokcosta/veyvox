use rstest::rstest;
use serde_json::{Value, json};
use veyvox_domain::ids::{ConversationId, RoleId, UserId};

use super::{
    spacing::{HEAD_GAP, SEPARATOR, VALUE_GAP},
    *,
};

fn option(name: &str, kind: &str) -> Value {
    json!({ "name": name, "description": format!("{name} it"), "type": kind })
}

fn needed(name: &str, kind: &str) -> Value {
    json!({ "name": name, "description": format!("{name} it"), "type": kind, "required": true })
}

fn step(name: &str, kind: &str, options: &[Value]) -> Value {
    json!({ "name": name, "description": format!("{name} it"), "type": kind, "options": options })
}

fn listing(name: &str, options: &[Value]) -> Listing {
    let offered: Offered = serde_json::from_value(json!({
        "id": "5", "botId": "9", "name": name, "description": name, "options": options,
        "updatedAt": 0,
        "bot": {
            "id": "9", "username": "player", "displayName": null, "avatar": null,
            "avatarColor": null,
        },
    }))
    .unwrap();
    Arc::new(offered)
}

fn play() -> Listing {
    let options = [
        needed("query", "string"),
        option("volume", "integer"),
        option("loop", "boolean"),
    ];
    listing("play", &options)
}

fn ban() -> Listing {
    let options = [
        needed("who", "user"),
        option("silent", "boolean"),
        option("reason", "string"),
    ];
    listing("ban", &options)
}

fn kick() -> Listing {
    let mut place = option("where", "channel");
    place["channelTypes"] = json!(["voice"]);
    let options = [
        needed("who", "user"),
        place,
        option("group", "role"),
        option("times", "integer"),
        option("reason", "string"),
    ];
    listing("kick", &options)
}

fn vol() -> Listing {
    let mut level = needed("level", "integer");
    level["choices"] =
        json!([{ "name": "quiet", "value": 20 }, { "name": "very loud", "value": 95 }]);
    let mut mode = option("mode", "string");
    mode["choices"] = json!([{ "name": "Shuffle", "value": "shuffle" }]);
    listing("vol", &[level, mode])
}

fn music() -> Listing {
    let options = [
        step(
            "play",
            "subcommand",
            &[needed("query", "string"), option("loud", "boolean")],
        ),
        step(
            "queue",
            "subcommand_group",
            &[
                step("add", "subcommand", &[needed("who", "user")]),
                step("list", "subcommand", &[]),
            ],
        ),
    ];
    listing("music", &options)
}

fn around() -> Around {
    let person = |id, names: &[&str]| {
        let names = names.iter().map(|name| (*name).to_owned()).collect();
        (UserId::new(id), names)
    };
    let channel = |id, name: &str, kind| (ConversationId::new(id), name.to_owned(), kind);
    Around {
        people: vec![
            person(1, &["bob", "Bob Smith"]),
            person(2, &["Ann", "Ann Lee"]),
            person(3, &["quddymusic", "Quddy"]),
        ],
        roles: vec![
            (RoleId::new(11), "Mods".to_owned()),
            (RoleId::new(12), "mods-old".to_owned()),
            (RoleId::new(13), "Night Shift".to_owned()),
        ],
        channels: vec![
            channel(21, "lounge", ChannelKind::Voice),
            channel(22, "general", ChannelKind::Text),
            channel(23, "general", ChannelKind::Voice),
            channel(24, "Big Voice", ChannelKind::Voice),
            channel(25, "Big Text", ChannelKind::Text),
        ],
    }
}

fn parse(listing: &Listing, text: &str) -> Result<Value, String> {
    let options = &listing.command.options;
    arguments::parse(options, text, &around()).map(Value::Object)
}

#[rstest]
#[case::plain_text_is_the_last_text("hello there", json!({ "query": "hello there" }))]
#[case::also_after_named_ones("volume:80 any name", json!({ "volume": 80, "query": "any name" }))]
#[case::several_words_in_quotes(
    r#"query:"hello world" loop:true"#, json!({ "query": "hello world", "loop": true })
)]
#[case::a_text_goes_on_until_the_next_name(
    "query:some long title volume:5", json!({ "query": "some long title", "volume": 5 })
)]
#[case::an_address_is_no_name(
    "https://example.org/a?b=c", json!({ "query": "https://example.org/a?b=c" })
)]
#[case::what_is_no_number_is_for_the_server_to_refuse(
    "volume:loud query:x", json!({ "volume": "loud", "query": "x" })
)]
#[case::numbers_that_are_not_finite_are_no_numbers("volume:inf", json!({ "volume": "inf" }))]
#[case::yes_is_true("loop:yes", json!({ "loop": true }))]
#[case::no_is_not("loop:no", json!({ "loop": false }))]
#[case::nothing("", json!({}))]
fn values_are_read(#[case] text: &str, #[case] expected: Value) {
    assert_eq!(parse(&play(), text), Ok(expected));
}

#[test]
fn text_that_no_value_takes_is_left_over() {
    let roll = listing("roll", &[option("sides", "integer")]);
    assert_eq!(
        parse(&roll, "sides:6 extra words"),
        Err("extra words".to_owned())
    );
}

#[rstest]
#[case::mentions(
    "who:<@7> group:<@&8> where:#lounge spamming",
    json!({ "who": "7", "group": "8", "where": "21", "reason": "spamming" })
)]
#[case::names_that_only_one_has(
    // Two channels have this name, but only one is for calls.
    "who:@ann group:@mods where:general", json!({ "who": "2", "group": "11", "where": "23" })
)]
#[case::a_display_name("who:quddy", json!({ "who": "3" }))]
#[case::a_name_in_quotes(r##"where:"#Big Voice""##, json!({ "where": "24" }))]
#[case::a_name_nobody_has(
    "who:@nobody where:#general2", json!({ "who": "@nobody", "where": "#general2" })
)]
#[case::names_of_several_words(
    "who:@Ann Lee group:@Night Shift where:#Big Voice times:3",
    json!({ "who": "2", "group": "13", "where": "24", "times": 3 })
)]
#[case::one_word_if_several_name_nobody(
    "who:bob was rude", json!({ "who": "1", "reason": "was rude" })
)]
#[case::a_channel_of_another_kind(
    "who:bob where:#Big Text", json!({ "who": "1", "where": "#Big", "reason": "Text" })
)]
fn names_become_ids(#[case] text: &str, #[case] expected: Value) {
    assert_eq!(parse(&kick(), text), Ok(expected));
}

#[test]
fn a_name_that_two_people_have_stays_as_written() {
    let mut around = around();
    around.people.push((UserId::new(4), vec!["BOB".to_owned()]));
    let read = arguments::parse(&kick().command.options, "who:bob", &around);
    assert_eq!(read.map(Value::Object), Ok(json!({ "who": "bob" })));
}

#[rstest]
#[case::by_name("level:quiet mode:Shuffle", json!({ "level": 20, "mode": "shuffle" }))]
#[case::by_name_in_quotes(r#"level:"very loud""#, json!({ "level": 95 }))]
#[case::by_value("level:95", json!({ "level": 95 }))]
#[case::neither("level:medium", json!({ "level": "medium" }))]
fn a_choice_is_written_by_name_or_value(#[case] text: &str, #[case] expected: Value) {
    assert_eq!(parse(&vol(), text), Ok(expected));
}

#[rstest]
#[case("who: <@7> silent: true", json!({ "who": "7", "silent": true }))]
#[case("who: silent: true", json!({ "silent": true }))]
#[case("reason: spam silent:true", json!({ "reason": "spam", "silent": true }))]
fn a_space_after_the_colon_is_no_value(#[case] text: &str, #[case] expected: Value) {
    assert_eq!(parse(&ban(), text), Ok(expected));
}

#[test]
fn what_is_missing_comes_first_if_it_cannot_be_left_out() {
    let play = play();
    let names = |draft| -> Vec<&str> {
        let missing = remaining(draft, &play.command).into_iter();
        missing.map(|option| option.name.as_str()).collect()
    };
    assert_eq!(names("/play query:x volume:3"), ["loop"]);
    assert_eq!(names("/play volume:3"), ["query", "loop"]);
    assert_eq!(names("/play "), ["query", "volume", "loop"]);
}

/// The offer for a draft in a few words: what it is, what is typed, and where it begins.
fn offered(draft: &str, listing: &Listing) -> Option<(&'static str, String, usize)> {
    Some(match offer(draft, &[], Some(listing), &around())? {
        Offer::Commands { typed } => ("commands", typed, 1),
        Offer::Steps { typed, .. } => {
            let from = draft.len() - typed.len();
            ("steps", typed, from)
        }
        Offer::Options { typed, from, .. } => ("options", typed, from),
        Offer::Values { typed, from, .. } => ("values", typed, from),
    })
}

#[rstest]
#[case::commands_until_a_space("/PL", play(), Some(("commands", "pl", 1)))]
#[case::nothing_without_a_slash("play", play(), None)]
#[case::nothing_for_another_command("/nope ", play(), None)]
#[case::names_after_the_command("/play ", play(), Some(("options", "", 6)))]
#[case::names_that_begin_so("/play VO", play(), Some(("options", "vo", 6)))]
#[case::names_after_a_value("/play query:x ", play(), Some(("options", "", 14)))]
#[case::nothing_in_free_text("/play hello wor", play(), None)]
#[case::nothing_for_an_unknown_name("/play vol:", play(), None)]
#[case::people("/ban who:", ban(), Some(("values", "", 9)))]
#[case::people_by_a_part_of_the_name("/ban who:@Bo", ban(), Some(("values", "bo", 9)))]
#[case::after_another_value("/ban who:<@7> silent:t", ban(), Some(("values", "t", 21)))]
#[case::no_values_for_a_text("/ban reason:", ban(), None)]
#[case::nothing_in_a_mention("/ban who:<@7", ban(), None)]
#[case::no_values_in_quotes("/ban who:\"bo", ban(), None)]
#[case::nothing_after_free_text("/ban hello who:", ban(), None)]
#[case::values_after_a_space("/ban who: ", ban(), Some(("values", "", 10)))]
#[case::names_after_a_value_and_a_space("/ban who: <@7> ", ban(), Some(("options", "", 15)))]
#[case::choices("/vol level:q", vol(), Some(("values", "q", 11)))]
#[case::the_second_word_of_a_name("/kick who:Bob Sm", kick(), Some(("values", "bob sm", 10)))]
#[case::names_right_after_a_space("/kick who:Bob ", kick(), Some(("options", "", 14)))]
#[case::names_after_a_name_of_two_words(
    "/kick who:Bob Smith ", kick(), Some(("options", "", 20))
)]
#[case::steps("/music ", music(), Some(("steps", "", 7)))]
#[case::steps_that_begin_so("/music Q", music(), Some(("steps", "q", 7)))]
#[case::steps_of_a_group("/music queue ", music(), Some(("steps", "", 13)))]
#[case::names_after_the_steps("/music play ", music(), Some(("options", "", 12)))]
#[case::values_after_the_steps("/music queue add who:b", music(), Some(("values", "b", 21)))]
fn something_is_offered(
    #[case] draft: &str,
    #[case] listing: Listing,
    #[case] expected: Option<(&'static str, &str, usize)>,
) {
    let expected = expected.map(|(what, typed, from)| (what, typed.to_owned(), from));
    assert_eq!(offered(draft, &listing), expected);
}

#[test]
fn the_picked_command_comes_before_others_of_that_name() {
    let (one, other) = (play(), Arc::new(Offered::clone(&play())));
    let commands = [one];
    let found = meant("/play x", &commands, Some(&other)).unwrap();
    assert!(Arc::ptr_eq(found, &other));
    let found = meant("/play x", &commands, None).unwrap();
    assert!(Arc::ptr_eq(found, &commands[0]));
}

/// The names and values that are framed.
fn framed<'a>(
    text: &'a str,
    listing: &Listing,
    around: Option<&Around>,
) -> Vec<(&'a str, &'a str)> {
    let frames = frames(text, &listing.command, &[], around);
    let frames = frames.into_iter();
    frames
        .map(|it| (&text[it.name..it.value], &text[it.value..it.end]))
        .collect()
}

#[test]
fn every_value_has_a_frame() {
    let text = "/play query:any long title volume:80 loop:";
    let expected = [
        ("query:", "any long title"),
        ("volume:", "80"),
        ("loop:", ""),
    ];
    assert_eq!(framed(text, &play(), None), expected);
    let text = r#"/play query:"a b" loop:true"#;
    let expected = [("query:", "\"a b\""), ("loop:", "true")];
    assert_eq!(framed(text, &play(), None), expected);
    assert_eq!(framed("/play", &play(), None), []);
    assert_eq!(framed("/roll sides:6", &play(), None), []);
    assert_eq!(framed("/music queue who:bob", &music(), None), []);
    assert_eq!(
        framed("/music queue add who:bob", &music(), None),
        [("who:", "bob")]
    );
}

#[test]
fn a_shown_mention_is_one_value() {
    let kick = kick();
    let text = "/kick who:@Bob Smith reason:spam";
    let unit = 10..20;
    let found = frames(text, &kick.command, std::slice::from_ref(&unit), None);
    assert_eq!(&text[found[0].value..found[0].end], "@Bob Smith");

    let text = "/kick who:Bob Smith times:3";
    let whole = [("who:", "Bob Smith"), ("times:", "3")];
    assert_eq!(framed(text, &kick, Some(&around())), whole);
    assert_eq!(framed(text, &kick, None)[0], ("who:", "Bob"));
}

#[test]
fn the_thin_space_belongs_to_the_name() {
    let text = format!("/ban{HEAD_GAP}who:{VALUE_GAP}<@7>{SEPARATOR}silent:{VALUE_GAP}");
    let expected = [("who:\u{2009}", "\u{2002}<@7>"), ("silent:\u{2009}", "")];
    assert_eq!(framed(&text, &ban(), None), expected);
}

fn spaced(text: &str, caret: usize) -> (String, usize) {
    space(text, &ban().command, caret)
}

#[test]
fn values_get_room() {
    let expected =
        format!("/ban{HEAD_GAP}who:{VALUE_GAP}<@7>{SEPARATOR}reason:{VALUE_GAP}too much spam");
    let pasted = "/ban who:<@7> reason: too much spam";
    assert_eq!(
        spaced(pasted, pasted.len()),
        (expected.clone(), expected.len())
    );
    assert_eq!(spaced(&expected, 3), (expected, 3));
}

#[test]
fn the_caret_goes_behind_a_new_colon() {
    let expected = format!("/ban{HEAD_GAP}who:{VALUE_GAP}");
    assert_eq!(spaced("/ban who:", 9), (expected.clone(), expected.len()));

    let whole = format!("{expected}{SEPARATOR}silent:{VALUE_GAP}");
    assert_eq!(spaced("/ban who: silent:", 9), (whole, expected.len()));
}

#[test]
fn line_breaks_and_other_commands_stay() {
    let expected = format!("/ban{HEAD_GAP}reason:{VALUE_GAP}a\nsilent:{VALUE_GAP}true");
    assert_eq!(spaced("/ban reason:a\nsilent:true", 0), (expected, 0));
    assert_eq!(spaced("/kick who:x", 0), ("/kick who:x".to_owned(), 0));
}

#[test]
fn a_space_stays_where_somebody_writes() {
    let before = format!("/ban{HEAD_GAP}who:{VALUE_GAP}<@7>");
    let after = format!("{SEPARATOR}reason:{VALUE_GAP}spam");
    let typed = format!("{before} {after}");
    let caret = before.len() + 1;
    assert_eq!(spaced(&typed, caret), (typed.clone(), caret));

    let named = format!("{before} silent:{after}");
    let start = format!("{before}{SEPARATOR}silent:{VALUE_GAP}");
    let expected = (format!("{start}{after}"), start.len());
    assert_eq!(spaced(&named, before.len() + " silent:".len()), expected);
}

#[test]
fn a_name_in_quotes_is_no_name() {
    let (text, _) = spaced(r#"/ban reason:"ask who:me" silent:true"#, 0);
    let expected =
        format!("/ban{HEAD_GAP}reason:{VALUE_GAP}\"ask who:me\"{SEPARATOR}silent:{VALUE_GAP}true");
    assert_eq!(text, expected);
    let ban = ban();
    let missing = remaining(&text, &ban.command);
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].name, "who");
}

#[test]
fn a_command_is_a_row_or_one_for_every_way_through_its_steps() {
    let rows = rows(&music()).into_iter();
    let rows: Vec<_> = rows
        .map(|row| (row.path.join(" "), row.description, row.options.len()))
        .collect();
    let row = |path: &str, text: &str, count| (path.to_owned(), text.to_owned(), count);
    let expected = [
        row("play", "play it", 2),
        row("queue add", "add it", 1),
        row("queue list", "list it", 0),
    ];
    assert_eq!(rows, expected);
    assert_eq!(super::rows(&play()).len(), 1);
}

#[test]
fn a_picked_row_begins_a_draft() {
    let begin = |row: &Row| begun(&row.listing.command, &row.path, &row.options);
    let rows = rows(&music());
    let play = format!("/music play{HEAD_GAP}query:{VALUE_GAP}");
    assert_eq!(begin(&rows[0]), (play.clone(), play.len()));
    let add = format!("/music queue add{HEAD_GAP}who:{VALUE_GAP}");
    assert_eq!(begin(&rows[1]), (add.clone(), add.len()));
    assert_eq!(begin(&rows[2]), ("/music queue list ".to_owned(), 18));

    let options = [needed("one", "string"), needed("two", "string")];
    let two = listing("two", &options);
    let (draft, caret) = begin(&super::rows(&two)[0]);
    let start = format!("/two{HEAD_GAP}one:{VALUE_GAP}");
    assert_eq!(caret, start.len());
    assert_eq!(draft, format!("{start}{SEPARATOR}two:{VALUE_GAP}"));
}

const PLACE: ConversationId = ConversationId::new(20);

fn order(draft: &str, listing: &Listing, kind: Kind) -> Result<Value, Unfinished> {
    let order = Order::read(draft, &listing.command, (kind, PLACE), &around())?;
    Ok(serde_json::to_value(order).unwrap())
}

#[test]
fn an_order_says_what_was_written() {
    let expected = json!({
        "botId": "9", "command": "music", "subcommand": ["queue", "add"],
        "options": { "who": "1" }, "channelId": "20",
    });
    assert_eq!(
        order("/MUSIC queue add who:bob", &music(), Kind::Channel),
        Ok(expected)
    );
    let expected = json!({
        "botId": "9", "command": "play", "options": { "query": "x" }, "dmChannelId": "20",
    });
    assert_eq!(order("/play x", &play(), Kind::Direct), Ok(expected));
    // The last word counts once the draft is sent.
    let list = order("/music queue list", &music(), Kind::Channel).unwrap();
    assert_eq!(list["subcommand"], json!(["queue", "list"]));
}

#[test]
fn an_order_needs_a_whole_path_and_nothing_left_over() {
    let steps = |names: &[&str]| {
        let names = names.iter().map(|name| (*name).to_owned()).collect();
        Err(Unfinished::Step(names))
    };
    let give = |draft| order(draft, &music(), Kind::Channel);
    assert_eq!(give("/music"), steps(&["play", "queue"]));
    assert_eq!(give("/music stop now"), steps(&["play", "queue"]));
    assert_eq!(give("/music queue"), steps(&["add", "list"]));
    let extra = Err(Unfinished::Extra("now".to_owned()));
    assert_eq!(give("/music queue list now"), extra);
}
