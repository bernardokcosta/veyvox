//! Looking for people one does not know yet. Only those who want to be found are.

use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
};

use serde::Serialize;
use veyvox_domain::ids::{ItemId, UserId};
use veyvox_protocol::{Status, User};
use veyvox_store::rusqlite::{Connection, params};

use crate::{
    App, Failure, Result,
    accounts::{PROFILE_COLUMNS, ProfileRow},
};

const FOUND_MAX: u32 = 10;
const PAGE_DEFAULT: u32 = 24;
const PAGE_MAX: u32 = 100;

/// Who can be found by `?2`, apart from `?1`. An empty text finds everybody.
const FINDABLE: &str = "discoverable = 1 AND is_deleted = 0 AND id <> ?1 \
    AND (instr(lower(username), lower(?2)) > 0 OR instr(lower(display_name), lower(?2)) > 0)";

/// Which part of the people that can be found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeoplePage {
    limit: u32,
    offset: u32,
}

impl PeoplePage {
    /// Reads the parameters of a request. What is no number is the usual one.
    #[must_use]
    pub fn parse(limit: Option<&str>, offset: Option<&str>) -> Self {
        let number = |text: Option<&str>| text.and_then(|text| text.parse::<u32>().ok());
        let limit = number(limit).filter(|limit| *limit > 0);
        Self {
            limit: limit.unwrap_or(PAGE_DEFAULT).min(PAGE_MAX),
            offset: number(offset).unwrap_or_default(),
        }
    }
}

/// `GET /social/discover`.
#[derive(Debug, Clone, Serialize)]
pub struct People {
    /// The page.
    pub users: Vec<Stranger>,
    /// How many there are on all pages.
    pub total: u32,
}

/// Somebody who can be found, and what connects them with whoever looks.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Stranger {
    pub id: UserId,
    pub username: String,
    pub display_name: Option<String>,
    pub avatar: Option<String>,
    pub banner: Option<String>,
    pub avatar_color: Option<String>,
    pub bio: Option<String>,
    pub status: Status,
    pub custom_status: Option<String>,
    pub created_at: i64,
    pub is_bot: bool,
    pub mutual_friend_count: usize,
    pub mutual_space_count: usize,
    pub relationship: Relationship,
    /// The request between the two that waits for an answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<ItemId>,
}

/// What two people are to each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[expect(missing_docs, reason = "the names say it")]
pub enum Relationship {
    None,
    Friends,
    OutboundPending,
    InboundPending,
}

impl App {
    /// A few people whose name has `text` in it.
    ///
    /// # Errors
    ///
    /// Fails if they cannot be read.
    pub async fn find_people(&self, user_id: UserId, text: String) -> Result<Vec<User>> {
        if text.is_empty() {
            return Ok(Vec::new());
        }

        let app = self.clone();
        let page = PeoplePage {
            limit: FOUND_MAX,
            offset: 0,
        };
        self.store
            .read(move |connection| {
                let found = load_people(connection, user_id, &text, page)?;
                Ok::<_, Failure>(
                    found
                        .into_iter()
                        .map(|user| user.view(&app.presence))
                        .collect(),
                )
            })
            .await
    }

    /// A page of the people that can be found, newest first, and within the page those
    /// first with whom `user_id` shares most friends.
    ///
    /// # Errors
    ///
    /// Fails if they cannot be read.
    pub async fn discover_people(
        &self,
        user_id: UserId,
        text: String,
        page: PeoplePage,
    ) -> Result<People> {
        let app = self.clone();
        self.store
            .read(move |connection| {
                let total = connection
                    .prepare_cached(&format!("SELECT count(*) FROM users WHERE {FINDABLE}"))?
                    .query_row((user_id, &text), |row| row.get(0))?;
                let found = load_people(connection, user_id, &text, page)?;

                let known = Known::load(&app, connection, user_id)?;
                let mut users: Vec<_> = found
                    .into_iter()
                    .map(|user| known.describe(&app, user.view(&app.presence)))
                    .collect();
                users.sort_by_key(|user| Reverse((user.mutual_friend_count, user.created_at)));
                Ok::<_, Failure>(People { users, total })
            })
            .await
    }
}

fn load_people(
    connection: &Connection,
    user_id: UserId,
    text: &str,
    page: PeoplePage,
) -> Result<Vec<ProfileRow>> {
    let found = connection
        .prepare_cached(&format!(
            "SELECT {PROFILE_COLUMNS} FROM users WHERE {FINDABLE} \
             ORDER BY created_at DESC, id DESC LIMIT ?3 OFFSET ?4"
        ))?
        .query_map(params![user_id, text, page.limit, page.offset], |row| {
            ProfileRow::read(row, 0)
        })?
        .collect::<Result<_, _>>()?;
    Ok(found)
}

/// Whom somebody has to do with already.
struct Known {
    friends: HashSet<UserId>,
    spaces: Vec<std::sync::Arc<crate::facts::Space>>,
    requests: HashMap<UserId, (Relationship, ItemId)>,
}

impl Known {
    fn load(app: &App, connection: &Connection, user_id: UserId) -> Result<Self> {
        let requests = connection
            .prepare_cached(
                "SELECT id, from_id, to_id FROM friend_requests \
                 WHERE (from_id = ?1 OR to_id = ?1) AND status = 'pending'",
            )?
            .query_map([user_id], |row| {
                let (id, from_id, to_id) = (row.get(0)?, row.get(1)?, row.get(2)?);
                Ok(if from_id == user_id {
                    (to_id, (Relationship::OutboundPending, id))
                } else {
                    (from_id, (Relationship::InboundPending, id))
                })
            })?
            .collect::<Result<_, _>>()?;

        Ok(Self {
            friends: app.facts.friends_of(user_id).into_iter().collect(),
            spaces: app.facts.spaces_of(user_id),
            requests,
        })
    }

    fn describe(&self, app: &App, user: User) -> Stranger {
        let friends_of_user = app.facts.friends_of(user.id);
        let mutual_friends = friends_of_user
            .iter()
            .filter(|friend| self.friends.contains(friend));
        let mutual_spaces = self
            .spaces
            .iter()
            .filter(|space| space.members.contains_key(&user.id));
        let (relationship, request_id) = if self.friends.contains(&user.id) {
            (Relationship::Friends, None)
        } else {
            self.requests
                .get(&user.id)
                .map_or((Relationship::None, None), |(relationship, id)| {
                    (*relationship, Some(*id))
                })
        };

        Stranger {
            mutual_friend_count: mutual_friends.count(),
            mutual_space_count: mutual_spaces.count(),
            relationship,
            request_id,
            id: user.id,
            username: user.username,
            display_name: user.display_name,
            avatar: user.avatar,
            banner: user.banner,
            avatar_color: user.avatar_color,
            bio: user.bio,
            status: user.status,
            custom_status: user.custom_status,
            created_at: user.created_at,
            is_bot: user.is_bot,
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case(None, None, (24, 0))]
    #[case(Some("0"), Some("-1"), (24, 0))]
    #[case(Some("1000"), Some("30"), (100, 30))]
    fn a_page_is_kept_in_range(
        #[case] limit: Option<&str>,
        #[case] offset: Option<&str>,
        #[case] expected: (u32, u32),
    ) {
        let page = PeoplePage::parse(limit, offset);

        assert_eq!((page.limit, page.offset), expected);
    }
}
