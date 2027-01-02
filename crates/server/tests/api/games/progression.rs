//! What people reach in games, and who is best at them.

use serde_json::{Value, json};

use super::Table;
use crate::common::Answer;

/// A round in which these people got so many points, the best first.
fn round(space: &str, id: &str, results: &[(&str, i64)]) -> Value {
    let participants: Vec<_> = results
        .iter()
        .enumerate()
        .map(|(index, (user, xp))| {
            json!({
                "userId": user, "place": index + 1, "team": null, "score": xp * 10, "xp": xp,
                "outcome": "completed",
            })
        })
        .collect();
    json!({
        "roundId": id, "spaceId": space, "channelId": null, "scoringVersion": 1,
        "finishedAt": "2026-01-02T03:04:05.678Z", "participants": participants,
    })
}

async fn ranking(table: &Table, query: &str) -> Answer {
    let path = format!("/api/spaces/{}/games/dice/ranking{query}", table.space);
    table.scene.bob.get(&path).await
}

#[tokio::test]
async fn a_round_counts_once() {
    let table = Table::new().await;
    let (alice, bob) = (table.scene.alice.id.clone(), table.scene.bob.id.clone());
    table.open(&table.scene.alice).await.ok();
    let mut round = round(&table.space, "one", &[(&alice, 30), (&bob, 10)]);
    round["channelId"] = json!(table.channel);

    let settled = table
        .ask("progression.settleRound", json!([round]))
        .await
        .ok();
    round["participants"][0]["xp"] = json!(1000);
    let again = table
        .ask("progression.settleRound", json!([round]))
        .await
        .ok();

    assert_eq!(
        settled,
        json!({
            "roundId": "one", "status": "credited",
            "participants": [
                { "userId": alice, "place": 1, "team": null, "score": 300, "xp": 30, "outcome": "completed" },
                { "userId": bob, "place": 2, "team": null, "score": 100, "xp": 10, "outcome": "completed" },
            ],
        })
    );
    assert_eq!(again, settled);
    let ranking = ranking(&table, "").await;
    assert!(ranking.headers.contains("cache-control: no-store"));
    let ranking = ranking.ok();
    assert_eq!(ranking["total"], 2);
    assert_eq!(ranking["entries"][0]["totalXp"], 30);
}

#[tokio::test]
async fn whoever_has_as_many_points_shares_a_place() {
    let table = Table::new().await;
    let (alice, bob) = (table.scene.alice.id.clone(), table.scene.bob.id.clone());
    let carol = table.server.person("carol").await;
    table.server.join(&carol, &table.space).await;
    let dave = table.server.person("dave").await;
    table.server.join(&dave, &table.space).await;
    table.open(&table.scene.alice).await.ok();
    for (id, results) in [
        ("one", vec![(alice.as_str(), 20), (&bob, 10)]),
        ("two", vec![(&bob, 10), (&carol.id, 5)]),
    ] {
        let round = round(&table.space, id, &results);
        table
            .ask("progression.settleRound", json!([round]))
            .await
            .ok();
    }

    let whole = ranking(&table, "").await.ok();
    let page = ranking(&table, "?limit=1&offset=2").await.ok();

    let places: Vec<_> = whole["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            (
                entry["user"]["username"].as_str().unwrap(),
                entry["rank"].as_i64().unwrap(),
                entry["wins"].as_i64().unwrap(),
                entry["completedRounds"].as_i64().unwrap(),
            )
        })
        .collect();
    // Alice and Bob have 20 points and a win each, so the older account is first.
    assert_eq!(
        places,
        [("alice", 1, 1, 1), ("bob", 1, 1, 2), ("carol", 3, 0, 1)]
    );
    assert_eq!((&whole["limit"], &whole["offset"]), (&json!(25), &json!(0)));
    assert_eq!(page["entries"].as_array().unwrap().len(), 1);
    assert_eq!(page["entries"][0]["user"]["username"], "carol");
    assert_eq!(
        (&page["total"], &page["me"]["rank"]),
        (&json!(3), &json!(1))
    );

    let path = format!("/api/spaces/{}/games/dice/ranking", table.space);
    let nobody = dave.get(&path).await.ok()["me"].clone();
    assert_eq!(
        (
            &nobody["rank"],
            &nobody["totalXp"],
            &nobody["user"]["username"]
        ),
        (&Value::Null, &json!(0), &json!("dave"))
    );
    dave.delete(&format!("/api/spaces/{}/members/{}", table.space, dave.id))
        .await;
    let page = json!([table.space, carol.id, { "limit": 1, "offset": 0 }]);
    let seen = table.ask("progression.readRanking", page).await.ok();
    let user = &seen["entries"][0]["user"];
    assert_eq!(
        *user,
        json!({
            "userId": alice, "username": "alice", "displayName": "alice", "nickname": null,
            "avatarUrl": null, "avatarColor": user["avatarColor"],
        })
    );
    assert_eq!(whole["entries"][0]["user"], *user);
    assert_eq!(seen["me"]["rank"], 3);
}

#[tokio::test]
async fn who_gives_up_gets_nothing() {
    let table = Table::new().await;
    let (alice, bob) = (table.scene.alice.id.clone(), table.scene.bob.id.clone());
    table.open(&table.scene.alice).await.ok();
    let mut round = round(&table.space, "one", &[(&alice, 30), (&bob, 0)]);
    round["participants"][1]["outcome"] = json!("abandoned");
    round["participants"][1]["place"] = Value::Null;

    table
        .ask("progression.settleRound", json!([round]))
        .await
        .ok();

    let ranking = ranking(&table, "").await.ok();
    assert_eq!(ranking["total"], 1);
    assert_eq!(ranking["me"]["completedRounds"], 0);
}

#[tokio::test]
async fn a_round_that_cannot_be_is_refused_and_counts_nothing() {
    let table = Table::new().await;
    let (alice, bob) = (table.scene.alice.id.clone(), table.scene.bob.id.clone());
    let carol = table.server.person("carol").await;
    let other = carol
        .post("/api/spaces", &json!({ "name": "Other" }))
        .await
        .ok()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    table.open(&table.scene.alice).await.ok();
    let good = round(&table.space, "one", &[(&alice, 30), (&bob, 10)]);
    let with = |path: &str, value: Value| {
        let mut round = good.clone();
        *round.pointer_mut(path).unwrap() = value;
        round
    };

    for round in [
        with("/roundId", json!(" ")),
        with("/spaceId", json!(other)),
        with("/scoringVersion", json!(0)),
        with("/finishedAt", json!("yesterday")),
        with("/finishedAt", json!(-1)),
        with("/finishedAt", json!({})),
        with("/participants", json!([])),
        with("/participants/1/userId", json!(alice)),
        with("/participants/1/userId", json!(carol.id)),
        with("/participants/1/userId", json!("bob")),
        with("/participants/1/xp", json!(-1)),
        with("/participants/1/xp", json!(1.5)),
        with("/participants/1/place", json!(0)),
        with("/participants/1/outcome", json!("won")),
        with("/participants/1/outcome", json!("abandoned")),
    ] {
        let refused = table
            .ask("progression.settleRound", json!([round.clone()]))
            .await;
        assert_eq!(
            refused.refusal(),
            (400, "invalid_body".to_owned()),
            "{round}"
        );
    }
    assert_eq!(ranking(&table, "").await.ok()["total"], 0);
}

#[tokio::test]
async fn a_ranking_is_for_people_in_the_space_and_has_pages() {
    let table = Table::new().await;
    for query in ["?limit=0", "?limit=51", "?offset=-1", "?limit=x", "?page=2"] {
        let refused = ranking(&table, query).await;
        assert_eq!(
            refused.refusal(),
            (400, "invalid_body".to_owned()),
            "{query}"
        );
    }
    let carol = table.server.person("carol").await;
    let path = format!("/api/spaces/{}/games/dice/ranking", table.space);
    assert_eq!(
        carol.get(&path).await.refusal(),
        (403, "forbidden".to_owned())
    );
}
