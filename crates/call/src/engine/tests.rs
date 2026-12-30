use serde_json::{Value, json};

use super::*;

/// What the other program reads.
fn over_the_line(order: &EngineOrder) -> EngineOrder {
    serde_json::from_str(&serde_json::to_string(order).unwrap()).unwrap()
}

#[test]
fn a_yes_without_anything_more_does_not_arrive_as_a_no() {
    for data in [Value::Null, json!({}), json!({ "id": "one" })] {
        let answer = EngineOrder::Link(1, LinkOrder::Answer { ticket: 7, data });

        assert_eq!(over_the_line(&answer), answer);
    }
}
