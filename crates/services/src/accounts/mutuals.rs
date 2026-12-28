//! What two people have in common.

use serde::Serialize;
use veyvox_domain::ids::{SpaceId, UserId};
use veyvox_protocol::User;

use super::ProfileRow;
use crate::{App, Result, spaces::view::load_space};

/// `GET /users/{id}/mutuals`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct Mutuals {
    pub mutual_friends: Vec<User>,
    pub mutual_spaces: Vec<MutualSpace>,
}

/// A space both are in.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[expect(missing_docs, reason = "the names say it")]
pub struct MutualSpace {
    pub id: SpaceId,
    pub name: String,
    pub icon: Option<String>,
    pub avatar_color: Option<String>,
}

impl App {
    /// The friends and spaces two people share.
    ///
    /// # Errors
    ///
    /// Fails if they cannot be read.
    pub async fn mutuals(&self, one: UserId, other: UserId) -> Result<Mutuals> {
        let app = self.clone();
        let friends_of_other = self.facts.friends_of(other);
        let mut friends = self.facts.friends_of(one);
        friends.retain(|friend| friends_of_other.contains(friend));
        friends.sort_unstable();
        let mut spaces = self.facts.spaces_of(one);
        spaces.retain(|space| space.members.contains_key(&other));

        self.store
            .read(move |connection| {
                let mut mutuals = Mutuals {
                    mutual_friends: Vec::new(),
                    mutual_spaces: Vec::new(),
                };
                for friend in friends {
                    let friend = ProfileRow::load(connection, friend)?;
                    mutuals
                        .mutual_friends
                        .extend(friend.map(|friend| friend.view(&app.presence)));
                }
                for space in spaces {
                    let space = load_space(connection, space.id)?.map(|space| MutualSpace {
                        id: space.id,
                        name: space.name,
                        icon: space.icon,
                        avatar_color: space.avatar_color,
                    });
                    mutuals.mutual_spaces.extend(space);
                }
                Ok(mutuals)
            })
            .await
    }
}
