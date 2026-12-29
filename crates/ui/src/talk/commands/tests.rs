//! What the list shows, and what picking from it writes.

use std::{collections::BTreeSet, sync::Arc};

use rstest::rstest;
use serde_json::{Value as Json, json};
use veyvox_client::{
    commands::{Around, Listing, offer},
    world::{
        World,
        fixtures::{GENERAL, SPACE, VOICE, channel, hear, world},
    },
};
use veyvox_domain::ids::UserId;

use super::choices::{Choice, choices};

fn listing(name: &str, options: &Json) -> Listing {
    let offered = json!({
        "id": "5", "botId": "9", "name": name, "description": name, "options": options,
        "updatedAt": 0,
        "bot": { "id": "9", "username": "player", "displayName": null, "avatar": null,
            "avatarColor": null },
    });
    Arc::new(serde_json::from_value(offered).unwrap())
}

fn option(name: &str, kind: &str) -> Json {
    json!({ "name": name, "description": name, "type": kind })
}

fn commands() -> Vec<Listing> {
    let mut size = option("size", "string");
    size["choices"] = json!([
        { "name": "Very large", "value": "xl" },
        { "name": "small", "value": "small" },
    ]);
    let needed = json!({ "name": "who", "description": "whom", "type": "user", "required": true });
    vec![
        listing(
            "set",
            &json!([
                option("on", "boolean"),
                option("role", "role"),
                option("where", "channel"),
                option("who", "user"),
                size,
            ]),
        ),
        listing("ban", &json!([needed])),
        listing(
            "music",
            &json!([
                { "name": "stop", "description": "Stops", "type": "subcommand", "options": [] },
                { "name": "queue", "description": "Later", "type": "subcommand_group",
                    "options": [{ "name": "add", "description": "Adds", "type": "subcommand",
                        "options": [option("song", "string")] }] },
            ]),
        ),
    ]
}

/// What is listed for a draft, and the draft after the row at `index` was picked, with `|`
/// where the caret is.
fn list(world: &World, viewers: Option<&BTreeSet<UserId>>, draft: &str) -> Vec<(String, String)> {
    let commands = commands();
    let around = Around::of(world, GENERAL, viewers);
    let Some(offer) = offer(draft, &commands, None, &around) else {
        return Vec::new();
    };
    choices(&offer, draft, &commands, world, GENERAL, viewers)
        .iter()
        .map(|choice| {
            let label = match choice {
                Choice::Command(row) => {
                    let mut words = vec![row.listing.command.name.clone()];
                    words.extend(row.path.iter().cloned());
                    words.join(" ")
                }
                Choice::Step(option) | Choice::Option(option) => option.name.clone(),
                Choice::Value(value) => match &value.detail {
                    Some(detail) => format!("{} ({detail})", value.label),
                    None => value.label.clone(),
                },
            };
            let (mut written, caret) = choice.write(draft, &offer);
            written.insert(caret, '|');
            (label, written)
        })
        .collect()
}

fn labels(world: &World, draft: &str) -> Vec<String> {
    let rows = list(world, None, draft).into_iter();
    rows.map(|(label, _)| label).collect()
}

/// A space with a channel of two words.
fn place() -> World {
    let mut world = world();
    let mut lounge = channel(VOICE, "voice", 9, None);
    lounge["name"] = json!("the lounge");
    hear(
        &mut world,
        json!({ "type": "channel_updated", "channel": lounge, "spaceId": SPACE }),
    );
    world
}

#[test]
fn every_way_through_a_command_has_a_row() {
    let world = place();
    let all = ["set", "ban", "music stop", "music queue add"];
    assert_eq!(labels(&world, "/"), all);
    assert_eq!(labels(&world, "/US"), ["music stop", "music queue add"]);
    assert_eq!(labels(&world, "/nothing"), Vec::<String>::new());
}

#[rstest]
#[case::with_a_needed_value("/ba", "/ban\u{2003}who:\u{2009}\u{2002}|")]
#[case::without_one("/se", "/set |")]
#[case::a_group("/music q", "/music queue |")]
#[case::a_step("/music queue a", "/music queue add |")]
#[case::a_name("/set on", "/set\u{2003}on:\u{2009}\u{2002}|")]
#[case::a_value("/set on:t", "/set on:true|")]
#[case::a_choice_of_two_words("/set size:very", "/set size:\"Very large\"|")]
#[case::a_channel_of_two_words("/set where:loun", "/set where:\"#the lounge\"|")]
fn picking_a_row_writes_it(#[case] draft: &str, #[case] expected: &str) {
    let rows = list(&place(), None, draft);
    assert_eq!(rows.first().unwrap().1, expected);
}

#[test]
fn values_are_listed_by_what_the_option_takes() {
    let world = place();
    assert_eq!(labels(&world, "/set on:"), ["true", "false"]);
    assert_eq!(labels(&world, "/set size:"), ["Very large (xl)", "small"]);
    assert_eq!(labels(&world, "/set role:11"), ["role11"]);
    let channels = labels(&world, "/set where:");
    assert!(channels.contains(&"#the lounge (voice)".to_owned()));
}

#[test]
fn only_whoever_sees_the_channel_is_offered() {
    let world = place();
    let everybody = list(&world, None, "/set who:");
    assert!(everybody.len() > 1);

    let one = BTreeSet::from([UserId::new(2)]);
    let rows = list(&world, Some(&one), "/set who:");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].1, "/set who:<@2>|");
}
