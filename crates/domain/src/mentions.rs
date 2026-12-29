//! Who a message mentions.
//!
//! `<@id>` is a person, `<@&id>` a role, `<@&owner>` the owner of the space, and
//! `@everyone` or `@here` everybody. Inside code they are only text. The clients read
//! messages the same way (`packages/shared/src/mentions.ts`).

use std::collections::BTreeSet;

use crate::ids::{RoleId, UserId};

const FENCE: &str = "```";

/// A role that is mentioned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RoleMention {
    /// Whoever owns the space.
    Owner,
    /// Everybody with this role.
    Role(RoleId),
}

/// Everybody a message mentions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Mentions {
    /// These people.
    pub users: BTreeSet<UserId>,
    /// Everybody with these roles.
    pub roles: BTreeSet<RoleMention>,
    /// Everybody who can see the message.
    pub everyone: bool,
}

/// Who somebody is, to tell whether they are meant.
#[derive(Debug, Clone, Copy)]
pub struct Reader<'a> {
    /// Their id.
    pub user_id: UserId,
    /// Their roles.
    pub roles: &'a [RoleId],
    /// Whether they own the space.
    pub is_owner: bool,
    /// They do not want to be meant by `@everyone`.
    pub suppresses_everyone: bool,
    /// They do not want to be meant by a role.
    pub suppresses_roles: bool,
}

impl Mentions {
    /// Reads the text of a message.
    #[must_use]
    pub fn parse(content: &str) -> Self {
        let mut mentions = Self::default();
        for part in parts(content) {
            match part {
                Part::Text(_) => {}
                Part::User(id, _) => {
                    mentions.users.insert(id);
                }
                Part::Role(role, _) => {
                    mentions.roles.insert(role);
                }
                Part::Everyone(_) => mentions.everyone = true,
            }
        }
        mentions
    }

    /// Whether this needs the permission to mention everyone: it means everybody, or
    /// a role that not anybody may mention. What was already `before` an edit does
    /// not count, so that somebody can still correct the rest of their message.
    #[must_use]
    pub fn need_permission(&self, before: &Self, is_free: impl Fn(RoleMention) -> bool) -> bool {
        (self.everyone && !before.everyone)
            || self
                .roles
                .difference(&before.roles)
                .any(|role| !is_free(*role))
    }

    /// Whether they mean somebody.
    #[must_use]
    pub fn reach(&self, reader: &Reader<'_>) -> bool {
        self.users.contains(&reader.user_id)
            || (self.everyone && !reader.suppresses_everyone)
            || (!reader.suppresses_roles
                && self.roles.iter().any(|role| match role {
                    RoleMention::Owner => reader.is_owner,
                    RoleMention::Role(id) => reader.roles.contains(id),
                }))
    }
}

/// A piece of the text of a message. Each has what is written there, so that the
/// pieces one after the other are the whole text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part<'a> {
    /// No mention. There can be several in a row.
    Text(&'a str),
    /// A person.
    User(UserId, &'a str),
    /// A role, or the owner.
    Role(RoleMention, &'a str),
    /// `@everyone` or `@here`.
    Everyone(&'a str),
}

/// The text of a message in pieces.
#[must_use]
pub const fn parts(content: &str) -> Parts<'_> {
    Parts {
        rest: content,
        before: None,
    }
}

/// What [`parts`] returns.
#[derive(Debug, Clone)]
pub struct Parts<'a> {
    rest: &'a str,
    before: Option<char>,
}

impl<'a> Iterator for Parts<'a> {
    type Item = Part<'a>;

    fn next(&mut self) -> Option<Part<'a>> {
        if self.rest.is_empty() {
            return None;
        }

        let text = |text: &'a str| (text.len(), Part::Text(text));
        let at = self.rest.find(['`', '<', '@']).unwrap_or(self.rest.len());
        let (length, part) = if at > 0 {
            text(self.rest.get(..at)?)
        } else {
            code_length(self.rest)
                .and_then(|length| self.rest.get(..length))
                .map(text)
                .or_else(|| read_token(self.rest))
                .or_else(|| read_everyone(self.rest, self.before))
                .or_else(|| self.rest.get(..1).map(text))?
        };

        let (read, after) = self.rest.split_at(length);
        self.before = read.chars().next_back();
        self.rest = after;
        Some(part)
    }
}

/// Reads `<@id>` or `<@&id>` at the start of `text` and returns how long it is.
fn read_token(text: &str) -> Option<(usize, Part<'_>)> {
    let inside = text.strip_prefix("<@")?;
    let (inside, _) = inside.split_once('>')?;
    let length = "<@>".len() + inside.len();
    let token = text.get(..length)?;

    let part = match inside.strip_prefix('&') {
        Some(role) => Part::Role(role.parse().ok()?, token),
        None => Part::User(inside.parse().ok()?, token),
    };
    Some((length, part))
}

/// Reads `@everyone` or `@here` on its own at the start of `text`.
fn read_everyone(text: &str, before: Option<char>) -> Option<(usize, Part<'_>)> {
    if before.is_some_and(|before| is_word(before) || before == '@') {
        return None;
    }

    let word = ["@everyone", "@here"]
        .into_iter()
        .find_map(|word| text.get(..word.len()).filter(|start| *start == word))?;
    let after = text.get(word.len()..)?.chars().next();
    if after.is_some_and(|after| is_word(after) || after == '-') {
        return None;
    }
    Some((word.len(), Part::Everyone(word)))
}

/// How long the code at the start of `text` is, if there is any.
#[must_use]
pub fn code_length(text: &str) -> Option<usize> {
    if let Some(end) = text
        .strip_prefix(FENCE)
        .and_then(|inside| inside.find(FENCE))
    {
        return Some(end + 2 * FENCE.len());
    }

    let end = text.strip_prefix('`')?.find('`')?;
    (end > 0).then_some(end + 2)
}

const fn is_word(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '_'
}

impl std::fmt::Display for RoleMention {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Owner => formatter.write_str("owner"),
            Self::Role(id) => id.fmt(formatter),
        }
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for RoleMention {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for RoleMention {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = std::borrow::Cow::<'de, str>::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

impl std::str::FromStr for RoleMention {
    type Err = <RoleId as std::str::FromStr>::Err;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text == "owner" {
            Ok(Self::Owner)
        } else {
            text.parse().map(Self::Role)
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const ALICE: UserId = UserId::new(1);
    const TEAM: RoleId = RoleId::new(2);

    fn reader() -> Reader<'static> {
        Reader {
            user_id: ALICE,
            roles: &[TEAM],
            is_owner: false,
            suppresses_everyone: false,
            suppresses_roles: false,
        }
    }

    #[test]
    fn a_message_mentions_people_roles_and_the_owner() {
        let mentions = Mentions::parse("hi <@1> and <@&2>, <@&owner>!");

        assert_eq!(mentions.users, [ALICE].into());
        assert_eq!(
            mentions.roles,
            [RoleMention::Owner, RoleMention::Role(TEAM)].into()
        );
        assert!(!mentions.everyone);
    }

    #[rstest]
    #[case::alone("@everyone", true)]
    #[case::here("look, @here!", true)]
    #[case::after_other_letters("é@everyone", true)]
    #[case::in_an_address("alice@everyone", false)]
    #[case::in_a_word("@everyones", false)]
    #[case::with_a_dash("@here-and-there", false)]
    #[case::twice_the_sign("@@everyone", false)]
    #[case::in_code("`@everyone`", false)]
    #[case::in_a_block("```\n@everyone ` \n```", false)]
    #[case::after_code("`x` @everyone", true)]
    #[case::after_an_open_block("``` @everyone", true)]
    #[case::between_empty_code("`` @everyone", true)]
    fn everyone_is_mentioned_only_by_a_word_of_its_own(
        #[case] content: &str,
        #[case] expected: bool,
    ) {
        assert_eq!(Mentions::parse(content).everyone, expected);
    }

    #[rstest]
    #[case("<@>")]
    #[case("<@x>")]
    #[case("<@1")]
    #[case("`<@1>`")]
    #[case("< @1>")]
    fn what_only_looks_like_a_mention_is_text(#[case] content: &str) {
        assert_eq!(Mentions::parse(content), Mentions::default());
    }

    #[test]
    fn the_parts_of_a_text_are_the_whole_text() {
        let content = "hi <@1>, `<@1>` and <@&owner> <x @here";

        let parts: Vec<_> = parts(content).collect();

        let written: String = parts
            .iter()
            .map(|part| match part {
                Part::Text(text)
                | Part::User(_, text)
                | Part::Role(_, text)
                | Part::Everyone(text) => *text,
            })
            .collect();
        assert_eq!(written, content);
        assert!(parts.contains(&Part::User(ALICE, "<@1>")));
        assert!(parts.contains(&Part::Text("`<@1>`")));
        assert!(parts.contains(&Part::Role(RoleMention::Owner, "<@&owner>")));
        assert_eq!(parts.last(), Some(&Part::Everyone("@here")));
    }

    #[test]
    fn an_edit_needs_permission_only_for_what_it_adds() {
        let before = Mentions::parse("@everyone <@&2>");
        let is_free = |role| role == RoleMention::Owner;

        assert!(before.need_permission(&Mentions::default(), is_free));
        assert!(!Mentions::parse("@here <@&2> <@&owner>").need_permission(&before, is_free));
        assert!(Mentions::parse("<@&3>").need_permission(&before, is_free));
    }

    #[test]
    fn a_mention_reaches_who_it_means_unless_they_do_not_want_it() {
        let quiet = Reader {
            suppresses_everyone: true,
            suppresses_roles: true,
            ..reader()
        };

        assert!(Mentions::parse("<@1>").reach(&quiet));
        assert!(
            Mentions::parse("@here").reach(&reader()) && !Mentions::parse("@here").reach(&quiet)
        );
        assert!(
            Mentions::parse("<@&2>").reach(&reader()) && !Mentions::parse("<@&2>").reach(&quiet)
        );
        assert!(!Mentions::parse("<@&owner>").reach(&reader()));
        assert!(Mentions::parse("<@&owner>").reach(&Reader {
            is_owner: true,
            ..reader()
        }));
    }
}
