//! The body of an incoming webhook of Slack, turned into the one of Discord, so that
//! both have the same checks and limits.

use serde_json::{Map, Value, json};

use super::payload::{
    Identity, MAX_CARDS, MAX_FIELDS, Post, Read, Unusable, discord, given, list, object,
};

/// Shown for the title or the value of a field that has none: a card needs both.
const NOTHING: &str = "\u{2013}";

/// The body of a Slack webhook. `own` is what the webhook is called.
pub(super) fn slack(body: &Value, own: &Identity) -> Read<Post> {
    let body = object(body)?;
    let content = text_of(body)?.map(|text| to_markdown(&text));
    let cards = list(body, "attachments", MAX_CARDS)?
        .iter()
        .filter_map(|attachment| card(attachment).transpose())
        .collect::<Read<Vec<_>>>()?;

    let post = json!({
        "content": content,
        "username": body.get("username"),
        "avatar_url": body.get("icon_url"),
        "embeds": cards,
    });
    discord(&post, own)
}

/// What something says. Slack shows the blocks, and `text` where it cannot.
fn text_of(from: &Map<String, Value>) -> Read<Option<String>> {
    let blocks = blocks(from.get("blocks"));
    if !blocks.is_empty() {
        return Ok(Some(blocks));
    }
    given(from, "text")
        .map(|text| text.as_str().map(str::to_owned).ok_or(Unusable::Invalid))
        .transpose()
}

/// The visible text of blocks: their text, their fields and the elements of a context.
fn blocks(blocks: Option<&Value>) -> String {
    let mut lines = Vec::new();
    for block in blocks.and_then(Value::as_array).into_iter().flatten() {
        let inner = ["fields", "elements"]
            .into_iter()
            .filter_map(|name| block.get(name)?.as_array())
            .flatten();
        lines.extend(
            block
                .get("text")
                .into_iter()
                .chain(inner)
                .filter_map(|item| item.get("text")?.as_str()),
        );
    }
    lines.join("\n")
}

/// An attachment as a card, or none if it shows nothing.
fn card(sent: &Value) -> Read<Option<Value>> {
    let sent = object(sent)?;
    let before = given(sent, "pretext")
        .map(|text| text.as_str().ok_or(Unusable::Invalid))
        .transpose()?;
    let text = text_of(sent)?;
    let texts: Vec<_> = before
        .into_iter()
        .chain(text.as_deref())
        .filter(|text| !text.is_empty())
        .collect();
    let text = texts.join("\n");
    let fields = list(sent, "fields", MAX_FIELDS)?
        .iter()
        .map(field)
        .collect::<Read<Vec<_>>>()?;

    let shows_more = ["title", "image_url", "thumb_url", "author_name", "footer"]
        .iter()
        .any(|name| sent.get(*name).is_some_and(is_something));
    let description = if !text.is_empty() {
        to_markdown(&text).into()
    } else if shows_more || !fields.is_empty() {
        Value::Null
    } else {
        match sent.get("fallback").filter(|text| is_something(text)) {
            Some(fallback) => fallback.clone(),
            None => return Ok(None),
        }
    };

    Ok(Some(json!({
        "title": sent.get("title"),
        "url": sent.get("title_link"),
        "description": description,
        "fields": fields,
        "color": color(sent.get("color")),
        "author": { "name": sent.get("author_name") },
        "footer": { "text": sent.get("footer") },
        "image": { "url": sent.get("image_url") },
        "thumbnail": { "url": sent.get("thumb_url") },
    })))
}

fn field(sent: &Value) -> Read<Value> {
    let sent = object(sent)?;
    let part = |name| {
        let value = sent.get(name).map_or_default(as_text);
        if is_something(&value) {
            value
        } else {
            NOTHING.into()
        }
    };
    let is_short = sent.get("short") == Some(&Value::Bool(true));
    Ok(json!({ "name": part("title"), "value": part("value"), "inline": is_short }))
}

/// Programs send numbers as values of fields. Anything else is refused later.
fn as_text(value: &Value) -> Value {
    match value {
        Value::Number(number) => {
            // JavaScript writes 3.0 as 3.
            let whole = number.as_f64().filter(|_| number.is_f64());
            whole
                .map_or_else(|| number.to_string(), |number| number.to_string())
                .into()
        }
        Value::Bool(value) => value.to_string().into(),
        Value::String(text) => to_markdown(text).into(),
        other => other.clone(),
    }
}

/// Whether JavaScript would take it for true, as the programs that send these expect.
fn is_something(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

fn color(color: Option<&Value>) -> Option<u32> {
    match color?.as_str()? {
        "good" => Some(0x2e_b8_86),
        "warning" => Some(0xda_a0_38),
        "danger" => Some(0xa3_02_00),
        color => {
            let digits = color.strip_prefix('#').unwrap_or(color);
            let is_color =
                digits.len() == 6 && digits.bytes().all(|digit| digit.is_ascii_hexdigit());
            u32::from_str_radix(digits, 16).ok().filter(|_| is_color)
        }
    }
}

/// A text of Slack as messages are written here. Code keeps its characters.
fn to_markdown(text: &str) -> String {
    let mut markdown = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let (plain, after) = rest.split_at(code_at(rest));
        let (code, after) = after.split_at(code_length(after).unwrap_or(0));
        markdown.push_str(&unescape(&markup(plain)));
        markdown.push_str(&unescape(code));
        rest = after;
    }
    markdown
}

/// Where the first code begins, or the end.
fn code_at(text: &str) -> usize {
    text.match_indices('`')
        .map(|(at, _)| at)
        .find(|at| {
            text.get(*at..)
                .is_some_and(|from| code_length(from).is_some())
        })
        .unwrap_or(text.len())
}

fn code_length(text: &str) -> Option<usize> {
    const FENCE: &str = "```";
    let block = text
        .strip_prefix(FENCE)
        .and_then(|inside| inside.find(FENCE))
        .map(|end| end + 2 * FENCE.len());
    block.or_else(|| {
        let inside = text.strip_prefix('`')?;
        let end = inside.find(['`', '\n'])?;
        (end > 0 && inside.get(end..)?.starts_with('`')).then_some(end + 2)
    })
}

/// Slack writes `<`, `>` and `&` in another way. A mention written like that is text,
/// so it must not become one here.
fn unescape(text: &str) -> String {
    text.replace("&lt;@", "<@\u{200b}")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn markup(text: &str) -> String {
    doubled(&doubled(&links(text), '*'), '~')
}

/// `<address|name>` as a link, and `<!here>` and the like as text.
fn links(text: &str) -> String {
    let mut written = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        let (before, from) = rest.split_at(at);
        written.push_str(before);

        let end = from
            .get(1..)
            .and_then(|inside| inside.find(['<', '>']))
            .map(|end| end + 1)
            .filter(|end| from.get(*end..).is_some_and(|end| end.starts_with('>')));
        let link = end.and_then(|end| Some((link(from.get(1..end)?)?, from.get(end + 1..)?)));
        if let Some((link, after)) = link {
            written.push_str(&link);
            rest = after;
        } else {
            written.push('<');
            rest = from.get(1..).unwrap_or_default();
        }
    }
    written.push_str(rest);
    written
}

/// What stands between `<` and `>`, if it is more than text.
fn link(inside: &str) -> Option<String> {
    if let Some(broadcast) = inside.strip_prefix('!') {
        let whom = broadcast
            .split_once('|')
            .map_or(broadcast, |(whom, _)| whom);
        return matches!(whom, "channel" | "here" | "everyone").then(|| format!("@{whom}"));
    }

    let (address, name) = inside.split_once('|')?;
    let host = address
        .strip_prefix("https://")
        .or_else(|| address.strip_prefix("http://"))?;
    let is_link = !host.is_empty() && !address.contains(char::is_whitespace) && !name.is_empty();
    is_link.then(|| format!("[{name}](<{address}>)"))
}

/// Doubles the marks around marked words: Slack writes `*bold*` and `~gone~`.
fn doubled(text: &str, mark: char) -> String {
    let is_word = |character: char| {
        character.is_ascii_alphanumeric() || character == '_' || character == mark
    };
    let mut written = String::with_capacity(text.len());
    let mut rest = text;
    let mut before = None;
    while let Some(at) = rest.find(mark) {
        let (skipped, from) = rest.split_at(at);
        written.push_str(skipped);
        before = skipped.chars().next_back().or(before);

        let inside = from.get(1..).unwrap_or_default();
        let marked = inside
            .find([mark, '\n'])
            .filter(|_| !before.is_some_and(is_word))
            .and_then(|end| Some((inside.get(..end)?, inside.get(end..)?.strip_prefix(mark)?)))
            .filter(|(marked, after)| {
                !marked.is_empty() && marked.trim() == *marked && !after.starts_with(is_word)
            });
        written.push(mark);
        if let Some((marked, after)) = marked {
            written.push(mark);
            written.push_str(marked);
            written.push(mark);
            written.push(mark);
            rest = after;
        } else {
            rest = inside;
        }
        before = Some(mark);
    }
    written.push_str(rest);
    written
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    fn own() -> Identity {
        Identity {
            name: "Deploys".to_owned(),
            avatar: None,
        }
    }

    #[rstest]
    #[case(
        "*bold* ~gone~ <https://a.test/x|the build> `*code*` a &amp; b",
        "**bold** ~~gone~~ [the build](<https://a.test/x>) `*code*` a & b"
    )]
    #[case("```*a* <!here>``` *b*", "```*a* <!here>``` **b**")]
    #[case::not_marked("2*3*4 * a * *b * *\n*", "2*3*4 * a * *b * *\n*")]
    #[case::one_after_the_other("*a* *b*, (*c*)", "**a** **b**, (**c**)")]
    #[case::no_link("<https://a.test> <b|c> a < b", "<https://a.test> <b|c> a < b")]
    #[case::to_everybody(
        "<!here> <!channel|channel> &lt;@123&gt;",
        "@here @channel <@\u{200b}123>"
    )]
    #[case::escaped_twice("&amp;lt;", "&lt;")]
    fn slack_writes_markup_in_another_way(#[case] slack: &str, #[case] markdown: &str) {
        assert_eq!(to_markdown(slack), markdown);
    }

    #[test]
    fn blocks_are_shown_and_not_the_text_for_who_cannot_show_them() {
        let body = json!({ "text": "fallback", "blocks": [
            { "type": "header", "text": { "type": "plain_text", "text": "Title" } },
            { "type": "divider" },
            { "type": "section", "fields": [{ "type": "mrkdwn", "text": "*A*" }] },
        ] });

        assert_eq!(
            slack(&body, &own()).unwrap().content.unwrap(),
            "Title\n**A**"
        );
    }

    #[test]
    fn attachments_become_cards_with_numbers_and_gaps() {
        let attachments = json!([
            { "fallback": "f", "color": "danger", "title": "Alert", "title_link": "https://a.test/",
              "fields": [{ "title": "Count", "value": 3.0, "short": true }, { "title": "", "value": "x" }] },
            { "color": "good" },
            { "fallback": "only this" },
            { "pretext": "before", "text": "*after*", "color": "#ABCDEF" },
        ]);
        let expected = json!({ "embeds": [
            { "title": "Alert", "url": "https://a.test/", "color": 0x00a3_0200, "fields": [
                { "name": "Count", "value": "3", "inline": true }, { "name": NOTHING, "value": "x" }] },
            { "description": "only this" },
            { "description": "before\n**after**", "color": 0x00ab_cdef },
        ] });

        assert_eq!(
            slack(&json!({ "attachments": attachments }), &own()),
            discord(&expected, &own())
        );
    }

    #[rstest]
    #[case(json!(null))]
    #[case(json!({ "text": 5 }))]
    #[case(json!({ "text": "x", "attachments": "y" }))]
    #[case(json!({ "attachments": [{ "text": "x", "fields": [{ "title": {}, "value": "y" }] }] }))]
    fn what_slack_would_not_send_is_refused(#[case] body: Value) {
        assert_eq!(slack(&body, &own()), Err(Unusable::Invalid));
    }
}
