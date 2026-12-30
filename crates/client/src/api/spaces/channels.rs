//! Channels and categories, what they change about permissions, and what to be told about
//! them.

use veyvox_domain::{
    ids::{CategoryId, ConversationId},
    permissions::OverrideTarget,
};
use veyvox_protocol::{
    Category, Channel, NotificationSetting,
    channels::{
        CreateCategory, CreateChannel, EditCategory, EditChannel, EditNotifications, NewLayout,
        Override, Seen, SetOverride,
    },
};

use super::{Answer, Api, Deserialize, Method, SpaceId, with};

/// What an override is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// One channel.
    Channel(ConversationId),
    /// Every channel of a category that has none of its own.
    Category(CategoryId),
}

impl Scope {
    fn path(self) -> String {
        match self {
            Self::Channel(id) => format!("/channels/{id}/overrides"),
            Self::Category(id) => format!("/categories/{id}/overrides"),
        }
    }
}

/// The answer to a change of overrides: what they are now.
#[derive(Deserialize)]
struct Changed {
    version: String,
}

impl Api {
    /// Makes a channel, below all others.
    ///
    /// # Errors
    ///
    /// Refused without `MANAGE_CHANNELS`, and a name or topic that is not all right.
    pub async fn create_channel(&self, id: SpaceId, channel: &CreateChannel) -> Answer<Channel> {
        self.ask(
            Method::POST,
            &format!("/spaces/{id}/channels"),
            Some(channel),
        )
        .await
    }

    /// Changes a channel.
    ///
    /// # Errors
    ///
    /// Refused without `MANAGE_CHANNELS`.
    pub async fn change_channel(
        &self,
        id: ConversationId,
        change: &EditChannel,
    ) -> Answer<Channel> {
        self.ask(Method::PATCH, &format!("/channels/{id}"), Some(change))
            .await
    }

    /// Deletes a channel with everything in it.
    ///
    /// # Errors
    ///
    /// Refused without `MANAGE_CHANNELS`.
    pub async fn delete_channel(&self, id: ConversationId) -> Answer<()> {
        self.tell(Method::DELETE, &format!("/channels/{id}"), None::<&()>)
            .await
    }

    /// Puts the channels and categories of a space in another order.
    ///
    /// # Errors
    ///
    /// Refused without `MANAGE_CHANNELS`.
    pub async fn arrange_channels(&self, id: SpaceId, layout: &NewLayout) -> Answer<()> {
        let path = format!("/spaces/{id}/channel-layout");
        self.tell(Method::PATCH, &path, Some(layout)).await
    }

    /// Makes a category, below all others.
    ///
    /// # Errors
    ///
    /// Refused without `MANAGE_CHANNELS`.
    pub async fn create_category(&self, id: SpaceId, name: &str) -> Answer<Category> {
        let category = CreateCategory {
            name: name.to_owned(),
        };
        let path = format!("/spaces/{id}/categories");
        self.ask(Method::POST, &path, Some(&category)).await
    }

    /// Changes a category.
    ///
    /// # Errors
    ///
    /// Refused without `MANAGE_CHANNELS`.
    pub async fn change_category(&self, id: CategoryId, change: &EditCategory) -> Answer<Category> {
        self.ask(Method::PATCH, &format!("/categories/{id}"), Some(change))
            .await
    }

    /// Deletes a category. Its channels stay.
    ///
    /// # Errors
    ///
    /// Refused without `MANAGE_CHANNELS`.
    pub async fn delete_category(&self, id: CategoryId) -> Answer<()> {
        self.tell(Method::DELETE, &format!("/categories/{id}"), None::<&()>)
            .await
    }

    /// What a channel or category changes about permissions.
    ///
    /// # Errors
    ///
    /// Refused without `MANAGE_ROLES`.
    pub async fn overrides(&self, scope: Scope) -> Answer<Vec<Override>> {
        self.get(&scope.path()).await
    }

    /// Changes that for a role or a person. Returns the version it has now.
    ///
    /// # Errors
    ///
    /// `overrides_conflict` if somebody else changed it meanwhile, and see
    /// `docs/systems/permissions.md`, "Hierarchy".
    pub async fn set_override(&self, scope: Scope, change: &SetOverride) -> Answer<String> {
        let answer: Changed = self.ask(Method::PUT, &scope.path(), Some(change)).await?;
        Ok(answer.version)
    }

    /// Takes it away again, if it still is as in `version`.
    ///
    /// # Errors
    ///
    /// As for [`Api::set_override`].
    pub async fn delete_override(
        &self,
        scope: Scope,
        target: OverrideTarget,
        version: &str,
    ) -> Answer<()> {
        let (kind, id) = match target {
            OverrideTarget::Role(id) => ("role", id.to_string()),
            OverrideTarget::Member(id) => ("member", id.to_string()),
        };
        let path = format!("{}/{kind}/{id}", scope.path());
        self.tell(
            Method::DELETE,
            &with(&path, "version", version),
            None::<&()>,
        )
        .await
    }

    /// Gives a channel the overrides of its category. `version` is of all it had.
    ///
    /// # Errors
    ///
    /// As for [`Api::set_override`].
    pub async fn follow_category(&self, id: ConversationId, version: String) -> Answer<()> {
        let seen = Seen {
            version: Some(version),
        };
        let path = format!("{}/sync", Scope::Channel(id).path());
        self.tell(Method::POST, &path, Some(&seen)).await
    }

    /// Changes what one is told about a space, or about one of its channels.
    ///
    /// # Errors
    ///
    /// Only what can go wrong with every question.
    pub async fn change_notifications(
        &self,
        id: SpaceId,
        channel: Option<ConversationId>,
        change: &EditNotifications,
    ) -> Answer<NotificationSetting> {
        let path = channel.map_or_else(
            || format!("/spaces/{id}/notification-settings"),
            |channel| format!("/channels/{channel}/notification-settings"),
        );
        self.ask(Method::PATCH, &path, Some(change)).await
    }
}
