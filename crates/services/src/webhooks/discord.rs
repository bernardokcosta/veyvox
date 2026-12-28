//! A message as the API of Discord returns it, for a program that waits for it.

use serde_json::{Map, Value, json};
use veyvox_protocol::{Embed, Message};

/// The message `webhook_id` posted, called `name`.
pub(super) fn message(message: &Message, webhook_id: &str, name: &str) -> Value {
    json!({
        "id": message.id,
        "type": 0,
        "channel_id": message.place.channel_id,
        "webhook_id": webhook_id,
        "author": { "id": webhook_id, "username": name, "avatar": null, "discriminator": "0000", "bot": true },
        "content": message.content.as_deref().unwrap_or_default(),
        "timestamp": timestamp(message.created_at),
        "edited_timestamp": null,
        "tts": false,
        "pinned": false,
        "mention_everyone": false,
        "mentions": [],
        "mention_roles": message.mention_role_ids.as_deref().unwrap_or_default(),
        "attachments": [],
        "embeds": message.embeds.iter().map(card).collect::<Vec<_>>(),
    })
}

fn card(embed: &Embed) -> Value {
    let of_card = |name: &str| embed.card.get(name).cloned();
    let color = embed
        .color
        .as_deref()
        .and_then(|color| u32::from_str_radix(color.strip_prefix('#')?, 16).ok());
    let url = Some(embed.url.as_str()).filter(|url| !url.is_empty());

    let parts = [
        ("title", embed.title.as_deref().map(Value::from)),
        ("description", embed.description.as_deref().map(Value::from)),
        ("url", url.map(Value::from)),
        ("color", color.map(Value::from)),
        ("fields", of_card("fields")),
        (
            "author",
            of_card("author").map(|name| json!({ "name": name })),
        ),
        (
            "footer",
            of_card("footer").map(|text| json!({ "text": text })),
        ),
        (
            "image",
            embed.image.as_ref().map(|url| json!({ "url": url })),
        ),
        (
            "thumbnail",
            of_card("thumbnail").map(|url| json!({ "url": url })),
        ),
    ];
    let parts = parts
        .into_iter()
        .filter_map(|(name, value)| Some((name.to_owned(), value?)));
    let mut card = Map::from_iter([("type".to_owned(), "rich".into())]);
    card.extend(parts);
    card.into()
}

/// A time as JavaScript writes it: `2026-01-31T12:00:00.000Z`.
fn timestamp(milliseconds: i64) -> String {
    const DAY: i64 = 24 * 60 * 60 * 1000;
    let (year, month, day) = date(milliseconds.div_euclid(DAY));
    let time = milliseconds.rem_euclid(DAY);

    let (hours, minutes) = (time / 3_600_000, time / 60_000 % 60);
    let (seconds, milliseconds) = (time / 1000 % 60, time % 1000);
    format!("{year:04}-{month:02}-{day:02}T{hours:02}:{minutes:02}:{seconds:02}.{milliseconds:03}Z")
}

/// The date some days after the start of 1970.
///
/// Counted from the first of March of the year 0, so that a leap day is the last day of
/// its year, in cycles of 400 years, which all have the same number of days.
const fn date(days: i64) -> (i64, i64, i64) {
    const CYCLE: i64 = 146_097;
    let days = days + 719_468;
    let of_cycle = days.rem_euclid(CYCLE);
    let year_of_cycle =
        (of_cycle - of_cycle / 1460 + of_cycle / 36_524 - of_cycle / (CYCLE - 1)) / 365;
    let of_year = of_cycle - (365 * year_of_cycle + year_of_cycle / 4 - year_of_cycle / 100);

    // Five months from March on have 153 days, again and again.
    let month_from_march = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = if month_from_march < 10 {
        month_from_march + 3
    } else {
        month_from_march - 9
    };
    let year = year_of_cycle + days.div_euclid(CYCLE) * 400;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case(0, "1970-01-01T00:00:00.000Z")]
    #[case(951_782_400_000, "2000-02-29T00:00:00.000Z")]
    #[case(1_798_761_599_999, "2026-12-31T23:59:59.999Z")]
    #[case(4_107_542_400_000, "2100-03-01T00:00:00.000Z")]
    fn a_time_is_written_as_javascript_does(#[case] milliseconds: i64, #[case] expected: &str) {
        assert_eq!(timestamp(milliseconds), expected);
    }
}
