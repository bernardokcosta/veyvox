//! Friends, profiles, groups, and looking for things.

use base64::{Engine as _, prelude::BASE64_STANDARD};
use reqwest::Method;
use url::form_urlencoded;
use veyvox_domain::ids::{ConversationId, ItemId, RoleId, SpaceId, UserId};
use veyvox_protocol::{
    AnswerFriend, AskFriend, AskedFriend, ChangeGroup, Contained, CreateGroup, DmChannel,
    FoundMessages, GroupLook, InviteTarget, InviteToSpace, Member, Mutuals, Patch, People,
    RequestStatus, SentInvite, SidebarDms, TransferGroup, User, WithUser,
    channels::Viewers,
    game_icons::{GameIcon, GameIconUpload},
    spaces::{ChangeMember, ChangeSpace},
};

use super::{Answer, Api, Kind, with};

/// How many messages a search finds at once.
pub const FOUND_PAGE: usize = 25;

/// What to look for in a conversation. Everything that is not empty has to be true of a
/// message.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Search {
    /// A part of its text.
    pub text: String,
    /// The name its author signs in with.
    pub from: String,
    /// What is in it.
    pub has: Option<Contained>,
    /// The day it is older than, as `2026-01-31`.
    pub before: String,
    /// The day it is newer than.
    pub after: String,
}

impl Search {
    /// Whether nothing is looked for.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && !self.is_filtered()
    }

    /// Whether more than words are looked for.
    #[must_use]
    pub fn is_filtered(&self) -> bool {
        self.has.is_some()
            || [&self.from, &self.before, &self.after]
                .iter()
                .any(|text| !text.is_empty())
    }

    fn query(&self, offset: usize) -> String {
        let mut query = form_urlencoded::Serializer::new(String::new());
        let words = [
            ("q", self.text.trim()),
            ("from", &self.from),
            ("has", self.has.map_or("", Contained::as_str)),
            ("before", &self.before),
            ("after", &self.after),
        ];
        for (name, value) in words.into_iter().filter(|(_, value)| !value.is_empty()) {
            query.append_pair(name, value);
        }
        query.append_pair("offset", &offset.to_string());
        query.append_pair("limit", &FOUND_PAGE.to_string());
        query.finish()
    }
}

/// What people do.
impl Api {
    /// Brings the picture of a game, so that others see it.
    ///
    /// # Errors
    ///
    /// `game_icon_invalid_image`, `game_icon_collection_full`, `rate_limited`.
    pub async fn upload_game_icon(&self, picture: &[u8]) -> Answer<GameIcon> {
        let body = GameIconUpload {
            image: BASE64_STANDARD.encode(picture),
        };
        self.ask(Method::POST, "/game-icons", Some(&body)).await
    }
}

impl Api {
    /// Replaces the conversations that stay in the narrow strip.
    ///
    /// # Errors
    ///
    /// Refuses more than fifty.
    pub async fn keep_conversations(&self, ids: &[ConversationId]) -> Answer<()> {
        let body = SidebarDms {
            dm_channel_ids: ids.to_vec(),
        };
        self.tell(Method::PUT, "/users/@me/sidebar-dms", Some(&body))
            .await
    }

    /// An account as others see it.
    ///
    /// # Errors
    ///
    /// `user_not_found`.
    pub async fn user(&self, id: UserId) -> Answer<User> {
        self.get(&format!("/users/{id}")).await
    }

    /// What one has in common with somebody.
    ///
    /// # Errors
    ///
    /// Only what can go wrong with every question.
    pub async fn mutuals(&self, id: UserId) -> Answer<Mutuals> {
        self.get(&format!("/users/{id}/mutuals")).await
    }

    /// A few people whose name has this in it.
    ///
    /// # Errors
    ///
    /// `rate_limited`.
    pub async fn find_people(&self, name: &str) -> Answer<Vec<User>> {
        self.get(&with("/social/search", "q", name)).await
    }

    /// People who want to be found.
    ///
    /// # Errors
    ///
    /// `rate_limited`.
    pub async fn discover_people(&self) -> Answer<People> {
        self.get("/social/discover").await
    }

    /// Asks somebody to be friends.
    ///
    /// # Errors
    ///
    /// See `docs/systems/social.md`.
    pub async fn ask_friend(&self, username: &str) -> Answer<ItemId> {
        let ask = AskFriend {
            username: username.to_owned(),
        };
        let asked: AskedFriend = self
            .ask(Method::POST, "/social/requests", Some(&ask))
            .await?;
        Ok(asked.request_id)
    }

    /// Answers somebody who wants to be a friend.
    ///
    /// # Errors
    ///
    /// `friend_request_not_found` if they took it back.
    pub async fn answer_friend(&self, id: ItemId, is_yes: bool) -> Answer<()> {
        let status = if is_yes {
            RequestStatus::Accepted
        } else {
            RequestStatus::Declined
        };
        let path = format!("/social/requests/{id}");
        self.tell(Method::PATCH, &path, Some(&AnswerFriend { status }))
            .await
    }

    /// Takes a request to be friends back.
    ///
    /// # Errors
    ///
    /// `friend_request_not_found` if it was answered.
    pub async fn cancel_friend(&self, id: ItemId) -> Answer<()> {
        let path = format!("/social/requests/{id}");
        self.tell(Method::DELETE, &path, None::<&()>).await
    }

    /// The conversation with somebody, which is opened if there is none.
    ///
    /// # Errors
    ///
    /// Refused for somebody one has nothing in common with.
    pub async fn open_conversation(&self, with: UserId) -> Answer<DmChannel> {
        let user = WithUser {
            user_id: Some(with),
        };
        self.ask(Method::POST, "/dm", Some(&user)).await
    }

    /// Starts a group.
    ///
    /// # Errors
    ///
    /// `not_a_friend`, or too many people.
    pub async fn create_group(&self, group: &CreateGroup) -> Answer<DmChannel> {
        self.ask(Method::POST, "/dm/group", Some(group)).await
    }

    /// Adds somebody to a group.
    ///
    /// # Errors
    ///
    /// `not_a_friend`, or the group is full.
    pub async fn add_to_group(&self, id: ConversationId, added: UserId) -> Answer<DmChannel> {
        let user = WithUser {
            user_id: Some(added),
        };
        self.ask(Method::POST, &format!("/dm/{id}/members"), Some(&user))
            .await
    }

    /// Takes somebody out of the own group.
    ///
    /// # Errors
    ///
    /// Refused for whoever does not own it.
    pub async fn remove_from_group(&self, id: ConversationId, removed: UserId) -> Answer<()> {
        let path = format!("/dm/{id}/members/{removed}");
        self.tell(Method::DELETE, &path, None::<&()>).await
    }

    /// Gives the own group to somebody in it.
    ///
    /// # Errors
    ///
    /// Refused for whoever does not own it.
    pub async fn transfer_group(&self, id: ConversationId, new_owner: UserId) -> Answer<()> {
        let transfer = TransferGroup {
            new_owner_id: Some(new_owner),
        };
        self.tell(Method::POST, &format!("/dm/{id}/transfer"), Some(&transfer))
            .await
    }

    /// Changes the name or the picture of the own group.
    ///
    /// # Errors
    ///
    /// Refused for whoever does not own it.
    pub async fn change_group(
        &self,
        id: ConversationId,
        change: &ChangeGroup,
    ) -> Answer<GroupLook> {
        self.ask(Method::PATCH, &format!("/dm/{id}"), Some(change))
            .await
    }

    /// Sends a friend an invite to a space.
    ///
    /// # Errors
    ///
    /// `not_a_friend`, `already_member` or `invite_invalid`.
    pub async fn invite_friend(
        &self,
        friend: UserId,
        space: SpaceId,
        code: String,
    ) -> Answer<SentInvite> {
        let invite = InviteToSpace {
            target: Some(InviteTarget {
                user_id: Some(friend),
            }),
            space_id: Some(space),
            invite_code: Some(code),
            space_instance_origin: Some(String::new()),
        };
        self.ask(Method::POST, "/dm/space-invite", Some(&invite))
            .await
    }

    /// Looks for messages in a conversation, newest first.
    ///
    /// # Errors
    ///
    /// Refused for whoever cannot read it, and `rate_limited`.
    pub async fn search_messages(
        &self,
        kind: Kind,
        id: ConversationId,
        search: &Search,
        offset: usize,
    ) -> Answer<FoundMessages> {
        self.get(&format!(
            "{}/search?{}",
            kind.path(id),
            search.query(offset)
        ))
        .await
    }

    /// Who can see a channel.
    ///
    /// # Errors
    ///
    /// Refused for whoever cannot see it.
    pub async fn viewers(&self, id: ConversationId) -> Answer<Viewers> {
        self.get(&format!("/channels/{id}/viewers")).await
    }

    /// Calls a member something else in a space, or with `None` what they are called
    /// everywhere.
    ///
    /// # Errors
    ///
    /// Refused without `MANAGE_SPACE` for others than oneself.
    pub async fn set_nickname(
        &self,
        space: SpaceId,
        user: UserId,
        nickname: Option<String>,
    ) -> Answer<Member> {
        let change = ChangeMember {
            nickname: nickname.map_or(Patch::Clear, Patch::Set),
            ..ChangeMember::default()
        };
        self.change_member(space, user, &change).await
    }

    /// Gives a member these roles and no others.
    ///
    /// # Errors
    ///
    /// Refused without `MANAGE_ROLES`, and for roles above the own rank.
    pub async fn set_roles(
        &self,
        space: SpaceId,
        user: UserId,
        roles: &[RoleId],
    ) -> Answer<Member> {
        let change = ChangeMember {
            role_ids: Some(roles.iter().map(ToString::to_string).collect()),
            ..ChangeMember::default()
        };
        self.change_member(space, user, &change).await
    }

    /// Calls the owner of the own space something else, or with `None` what they are called
    /// everywhere.
    ///
    /// # Errors
    ///
    /// `space_owner_title_invalid`, and refused for whoever does not own it.
    pub async fn set_owner_title(&self, space: SpaceId, title: Option<String>) -> Answer<()> {
        let change = ChangeSpace {
            owner_title: title.map_or(Patch::Clear, Patch::Set),
            ..ChangeSpace::default()
        };
        self.change_space(space, &change).await.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[test]
    fn a_search_asks_only_for_what_was_filled_in() {
        let search = Search {
            text: " two words ".to_owned(),
            has: Some(Contained::Link),
            ..Search::default()
        };
        assert_eq!(search.query(50), "q=two+words&has=link&offset=50&limit=25");
    }

    #[rstest]
    #[case::nothing(Search::default(), true, false)]
    #[case::blanks(Search { text: "  ".to_owned(), ..Search::default() }, true, false)]
    #[case::words(Search { text: "x".to_owned(), ..Search::default() }, false, false)]
    #[case::an_author(Search { from: "bob".to_owned(), ..Search::default() }, false, true)]
    fn a_search_knows_what_it_is_for(
        #[case] search: Search,
        #[case] is_empty: bool,
        #[case] is_filtered: bool,
    ) {
        assert_eq!(
            (search.is_empty(), search.is_filtered()),
            (is_empty, is_filtered)
        );
    }
}
