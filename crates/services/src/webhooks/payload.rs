//! Turns what a program posts into a message: the body of a Discord webhook.
//!
//! Every value comes from somebody who only holds an address, so what is known is
//! copied piece by piece and everything else is dropped.

use serde::Serialize;
use serde_json::{Map, Value};
use url::Url;
use veyvox_domain::mentions::{Part, RoleMention, parts};
use veyvox_protocol::{Embed, EmbedId, ErrorCode};

use crate::{Refusal, messages::MAX_LENGTH, spaces::names::is_visible_line};

/// The longest name of a webhook, or of whom it writes as.
pub(super) const NAME_MAX: usize = 80;
/// How many cards a message has at most.
pub(super) const MAX_CARDS: usize = 10;
/// How many fields a card has at most.
pub(super) const MAX_FIELDS: usize = 25;
const TITLE_MAX: usize = 256;
const DESCRIPTION_MAX: usize = 4096;
const AUTHOR_MAX: usize = 256;
const FOOTER_MAX: usize = 2048;
const FIELD_NAME_MAX: usize = 256;
const FIELD_VALUE_MAX: usize = 1024;
/// All the text of all the cards.
const CARDS_TEXT_MAX: usize = 6000;
const URL_MAX: usize = 2048;
const MAX_ALLOWED_IDS: usize = 100;
const MENTION_KINDS: [&str; 3] = ["users", "roles", "everyone"];

/// As whom something is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Identity {
    pub name: String,
    pub avatar: Option<String>,
}

/// What a program wants to say.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Post {
    pub identity: Identity,
    pub content: Option<String>,
    /// The roles the sender lets alert. The space still decides whether they do.
    pub roles: Vec<RoleMention>,
    pub cards: Vec<Card>,
}

/// A card before it belongs to a message.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Card {
    title: Option<String>,
    description: Option<String>,
    url: String,
    image: Option<String>,
    thumbnail: Option<String>,
    color: Option<String>,
    author: Option<String>,
    footer: Option<String>,
    fields: Vec<Field>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct Field {
    name: String,
    value: String,
    inline: bool,
}

/// Why something cannot be posted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Unusable {
    /// Something that is there is not right.
    Invalid,
    TooLong,
    Empty,
}

pub(super) type Read<T> = Result<T, Unusable>;

impl From<Unusable> for crate::Failure {
    fn from(why: Unusable) -> Self {
        match why {
            Unusable::Invalid => ErrorCode::InvalidBody.into(),
            Unusable::TooLong => Refusal::new(ErrorCode::ContentTooLong)
                .with("max", MAX_LENGTH)
                .into(),
            Unusable::Empty => ErrorCode::MessageEmpty.into(),
        }
    }
}

impl Card {
    /// The card as clients get it.
    pub(super) fn into_embed(self, id: EmbedId, created_at: i64) -> Embed {
        let mut card = Map::new();
        for (name, text) in [
            ("author", self.author),
            ("footer", self.footer),
            ("thumbnail", self.thumbnail),
        ] {
            if let Some(text) = text {
                card.insert(name.to_owned(), text.into());
            }
        }
        if !self.fields.is_empty() {
            let fields = self.fields.into_iter().map(|field| {
                serde_json::json!({ "name": field.name, "value": field.value, "inline": field.inline })
            });
            card.insert("fields".to_owned(), fields.collect());
        }

        let message_id = match id {
            EmbedId::Card(message_id, _) => Some(message_id),
            EmbedId::Preview(_) => None,
        };
        Embed {
            id,
            message_id,
            dm_message_id: None,
            url: self.url,
            embed_type: "webhook".to_owned(),
            provider: None,
            title: self.title,
            description: self.description,
            image: self.image,
            embed_url: None,
            width: None,
            height: None,
            color: self.color,
            created_at,
            card,
        }
    }

    fn text_length(&self) -> usize {
        let texts = [&self.title, &self.description, &self.author, &self.footer];
        let fields = self
            .fields
            .iter()
            .flat_map(|field| [&field.name, &field.value]);
        texts
            .into_iter()
            .flatten()
            .chain(fields)
            .map(|text| length(text))
            .sum()
    }
}

/// As the programs that send these count.
fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// A value that is there. Programs send `null` for what they have not got.
pub(super) fn given<'a>(from: &'a Map<String, Value>, name: &str) -> Option<&'a Value> {
    from.get(name).filter(|value| !value.is_null())
}

fn text(from: &Map<String, Value>, name: &str, max: usize) -> Read<Option<String>> {
    let Some(value) = given(from, name) else {
        return Ok(None);
    };
    value
        .as_str()
        .filter(|text| length(text) <= max)
        .map(|text| (!text.trim().is_empty()).then(|| text.to_owned()))
        .ok_or(Unusable::Invalid)
}

pub(super) fn object(value: &Value) -> Read<&Map<String, Value>> {
    value.as_object().ok_or(Unusable::Invalid)
}

pub(super) fn list<'a>(from: &'a Map<String, Value>, name: &str, max: usize) -> Read<&'a [Value]> {
    let Some(value) = given(from, name) else {
        return Ok(&[]);
    };
    value
        .as_array()
        .filter(|list| list.len() <= max)
        .map(Vec::as_slice)
        .ok_or(Unusable::Invalid)
}

/// An address on the web without a password. It is only ever put into a link or a
/// picture of a client: this server never asks for it.
fn address(from: &Map<String, Value>, name: &str) -> Read<Option<String>> {
    let Some(text) = text(from, name, URL_MAX)? else {
        return Ok(None);
    };
    let url = Url::parse(text.trim()).map_err(|_| Unusable::Invalid)?;
    let is_plain = matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none();
    if is_plain {
        Ok(Some(url.into()))
    } else {
        Err(Unusable::Invalid)
    }
}

/// Something inside of something that may not be there.
fn inside<T>(
    from: &Map<String, Value>,
    name: &str,
    read: impl FnOnce(&Map<String, Value>) -> Read<Option<T>>,
) -> Read<Option<T>> {
    given(from, name).map_or(Ok(None), |inner| read(object(inner)?))
}

/// A name as it is stored: one visible line.
pub(super) fn name(sent: &str) -> Read<String> {
    let name = sent.trim();
    if (1..=NAME_MAX).contains(&length(name)) && is_visible_line(name) {
        Ok(name.to_owned())
    } else {
        Err(Unusable::Invalid)
    }
}

fn card(sent: &Value) -> Read<Card> {
    let sent = object(sent)?;
    let fields = list(sent, "fields", MAX_FIELDS)?
        .iter()
        .map(|field| {
            let field = object(field)?;
            Ok(Field {
                name: text(field, "name", FIELD_NAME_MAX)?.ok_or(Unusable::Invalid)?,
                value: text(field, "value", FIELD_VALUE_MAX)?.ok_or(Unusable::Invalid)?,
                inline: field.get("inline") == Some(&Value::Bool(true)),
            })
        })
        .collect::<Read<_>>()?;
    let card = Card {
        title: text(sent, "title", TITLE_MAX)?,
        description: text(sent, "description", DESCRIPTION_MAX)?,
        url: address(sent, "url")?.unwrap_or_default(),
        image: inside(sent, "image", |image| address(image, "url"))?,
        thumbnail: inside(sent, "thumbnail", |image| address(image, "url"))?,
        color: color(sent)?,
        author: inside(sent, "author", |author| text(author, "name", AUTHOR_MAX))?,
        footer: inside(sent, "footer", |footer| text(footer, "text", FOOTER_MAX))?,
        fields,
    };

    let shows_nothing = Card {
        url: String::new(),
        color: None,
        ..card.clone()
    } == Card::default();
    if shows_nothing {
        Err(Unusable::Invalid)
    } else {
        Ok(card)
    }
}

fn color(sent: &Map<String, Value>) -> Read<Option<String>> {
    let Some(color) = given(sent, "color") else {
        return Ok(None);
    };
    let is_color =
        |color: &f64| color.fract() == 0.0 && (0.0..=f64::from(0xff_ff_ff)).contains(color);
    let color = color.as_f64().filter(is_color).ok_or(Unusable::Invalid)?;

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "it is a colour"
    )]
    let color = color as u32;
    Ok(Some(format!("#{color:06x}")))
}

/// Whom the sender lets a message alert.
struct Allowed<'a> {
    all_users: bool,
    all_roles: bool,
    users: Vec<&'a str>,
    roles: Vec<&'a str>,
}

impl<'a> Allowed<'a> {
    fn read(body: &'a Map<String, Value>) -> Read<Self> {
        let Some(sent) = given(body, "allowed_mentions") else {
            return Ok(Self {
                all_users: true,
                all_roles: true,
                users: Vec::new(),
                roles: Vec::new(),
            });
        };
        let sent = object(sent)?;
        let texts = |name, max| {
            list(sent, name, max)?
                .iter()
                .map(|text| text.as_str().ok_or(Unusable::Invalid))
                .collect::<Read<Vec<_>>>()
        };

        let kinds = texts("parse", MENTION_KINDS.len())?;
        if !kinds.iter().all(|kind| MENTION_KINDS.contains(kind)) {
            return Err(Unusable::Invalid);
        }
        Ok(Self {
            all_users: kinds.contains(&"users"),
            all_roles: kinds.contains(&"roles"),
            users: texts("users", MAX_ALLOWED_IDS)?,
            roles: texts("roles", MAX_ALLOWED_IDS)?,
        })
    }

    /// The text, and the roles in it that may alert.
    ///
    /// Clients read whom a text mentions from the text, so a mention that is not
    /// allowed is broken with a space that nobody sees. Roles keep their text and only
    /// alert if they are returned, and everybody together is never alerted.
    fn apply(&self, content: &str) -> (String, Vec<RoleMention>) {
        let is_in = |id: String, ids: &[&str]| ids.contains(&id.as_str());
        let mut text = String::with_capacity(content.len());
        let mut roles = Vec::new();
        for part in parts(content) {
            match part {
                Part::User(id, _) if !self.all_users && !is_in(id.to_string(), &self.users) => {
                    text.push_str("<@\u{200b}");
                    text.push_str(&id.to_string());
                    text.push('>');
                }
                Part::Role(role, token) => {
                    let may_alert = self.all_roles || is_in(role.to_string(), &self.roles);
                    if may_alert && !roles.contains(&role) {
                        roles.push(role);
                    }
                    text.push_str(token);
                }
                Part::Text(part) | Part::User(_, part) | Part::Everyone(part) => {
                    text.push_str(part);
                }
            }
        }
        (text, roles)
    }
}

/// The body of a Discord webhook. `own` is what the webhook is called.
pub(super) fn discord(body: &Value, own: &Identity) -> Read<Post> {
    let body = object(body)?;
    let identity = Identity {
        name: text(body, "username", NAME_MAX)?
            .map_or_else(|| Ok(own.name.clone()), |sent| name(&sent))?,
        avatar: address(body, "avatar_url")?.or_else(|| own.avatar.clone()),
    };

    let content = given(body, "content")
        .map_or(Some(""), Value::as_str)
        .ok_or(Unusable::Invalid)?
        .trim();
    if length(content) > MAX_LENGTH {
        return Err(Unusable::TooLong);
    }
    let (content, roles) = Allowed::read(body)?.apply(content);
    // Breaking a mention makes it longer.
    if length(&content) > MAX_LENGTH {
        return Err(Unusable::TooLong);
    }

    let cards = list(body, "embeds", MAX_CARDS)?
        .iter()
        .map(card)
        .collect::<Read<Vec<_>>>()?;
    if cards.iter().map(Card::text_length).sum::<usize>() > CARDS_TEXT_MAX {
        return Err(Unusable::Invalid);
    }
    if content.is_empty() && cards.is_empty() {
        return Err(Unusable::Empty);
    }
    Ok(Post {
        identity,
        content: (!content.is_empty()).then_some(content),
        roles,
        cards,
    })
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use serde_json::json;
    use veyvox_domain::ids::{MessageId, RoleId};

    use super::*;

    fn own() -> Identity {
        Identity {
            name: "Deploys".to_owned(),
            avatar: Some("hook.png".to_owned()),
        }
    }

    #[track_caller]
    fn post(body: &Value) -> Post {
        discord(body, &own()).unwrap()
    }

    fn refusal(body: &Value) -> Unusable {
        discord(body, &own()).unwrap_err()
    }

    #[test]
    fn a_message_is_from_the_webhook_unless_it_says_from_whom() {
        let plain = post(&json!({ "content": " hi ", "username": "", "avatar_url": null }));
        assert_eq!(
            (plain.content.as_deref(), &plain.identity),
            (Some("hi"), &own())
        );

        let named = post(
            &json!({ "content": "hi", "username": "CI", "avatar_url": "https://example.com/a.png" }),
        );
        assert_eq!(
            named.identity,
            Identity {
                name: "CI".to_owned(),
                avatar: Some("https://example.com/a.png".to_owned())
            }
        );
    }

    #[rstest]
    #[case(json!("a\nb"))]
    #[case(json!("\u{202e}abc"))]
    #[case(json!("x".repeat(81)))]
    #[case(json!(5))]
    fn a_name_is_one_visible_line(#[case] name: Value) {
        let body = json!({ "content": "x", "username": name });

        assert_eq!(refusal(&body), Unusable::Invalid);
    }

    #[rstest]
    #[case("javascript:alert(1)")]
    #[case("data:image/png;base64,AA")]
    #[case("/api/uploads/other.png")]
    #[case("https://user:pw@example.com/a.png")]
    fn an_address_is_on_the_web_and_has_no_password(#[case] url: &str) {
        for body in [
            json!({ "content": "x", "avatar_url": url }),
            json!({ "embeds": [{ "title": "t", "url": url }] }),
            json!({ "embeds": [{ "image": { "url": url } }] }),
        ] {
            assert_eq!(refusal(&body), Unusable::Invalid);
        }
    }

    #[test]
    fn only_the_known_parts_of_a_card_are_kept() {
        let body = json!({ "embeds": [{
            "type": "rich", "title": "Build", "description": "", "url": "https://example.com", "color": 255,
            "html": "<b>", "provider": { "name": "x" },
            "author": { "name": "ci", "icon_url": "https://example.com/i.png" }, "footer": { "text": "end" },
            "fields": [{ "name": "Branch", "value": "main", "inline": true }],
        }] });

        let card = post(&body).cards.remove(0);
        let embed = card.into_embed(EmbedId::Card(MessageId::new(7), 0), 5);

        assert_eq!(
            serde_json::to_value(embed).unwrap(),
            json!({
                "id": "7-0", "messageId": "7", "dmMessageId": null, "createdAt": 5,
                "embedType": "webhook", "provider": null, "embedUrl": null, "width": null, "height": null,
                "image": null, "description": null, "title": "Build", "url": "https://example.com/",
                "color": "#0000ff", "author": "ci", "footer": "end",
                "fields": [{ "name": "Branch", "value": "main", "inline": true }],
            })
        );
    }

    #[test]
    fn a_message_holds_only_so_much() {
        let many = |count: usize, item: Value| vec![item; count];
        let field = json!({ "name": "a", "value": "b" });

        assert_eq!(
            refusal(&json!({ "content": "x".repeat(MAX_LENGTH + 1) })),
            Unusable::TooLong
        );
        for body in [
            json!({ "embeds": many(11, json!({ "title": "t" })) }),
            json!({ "embeds": [{ "description": "x".repeat(4000) }, { "description": "x".repeat(2001) }] }),
            json!({ "embeds": [{ "title": "t", "fields": many(26, field) }] }),
            json!({ "embeds": [{ "title": "t", "color": 0x0100_0000 }] }),
            json!({ "embeds": [{ "title": "t", "fields": [{ "name": "a", "value": "" }] }] }),
        ] {
            assert_eq!(refusal(&body), Unusable::Invalid);
        }
    }

    #[test]
    fn a_message_that_shows_nothing_is_refused() {
        assert_eq!(refusal(&json!({})), Unusable::Empty);
        assert_eq!(
            refusal(&json!({ "content": "  ", "embeds": [] })),
            Unusable::Empty
        );
        for body in [
            json!({ "embeds": [{}] }),
            json!({ "embeds": [{ "color": 5 }] }),
            json!(null),
            json!([]),
            json!("text"),
        ] {
            assert_eq!(refusal(&body), Unusable::Invalid);
        }
    }

    #[test]
    fn the_sender_says_whom_a_message_alerts() {
        const CONTENT: &str = "<@1> <@2> <@&9> `<@1>`";
        let with = |allowed: Value| {
            let post = post(&json!({ "content": CONTENT, "allowed_mentions": allowed }));
            (post.content.unwrap(), post.roles)
        };
        let nine = vec![RoleMention::Role(RoleId::new(9))];

        assert_eq!(with(json!(null)), (CONTENT.to_owned(), nine.clone()));
        assert_eq!(
            with(json!({ "parse": [] })),
            (
                "<@\u{200b}1> <@\u{200b}2> <@&9> `<@1>`".to_owned(),
                Vec::new()
            )
        );
        assert_eq!(
            with(json!({ "users": ["1"], "roles": ["9"] })),
            ("<@1> <@\u{200b}2> <@&9> `<@1>`".to_owned(), nine)
        );
        let unknown = json!({ "content": CONTENT, "allowed_mentions": { "parse": ["all"] } });
        assert_eq!(refusal(&unknown), Unusable::Invalid);
    }
}
