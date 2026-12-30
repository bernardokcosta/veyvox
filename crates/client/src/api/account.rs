//! The own account, its settings, and its bots.

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use veyvox_domain::{
    ids::{SpaceId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::{
    ChangeAccount, ChangePassword, DeleteAccount, User,
    bots::{AddBot, Bot, BotSpace, BotTokens, ChangeBot, NewBot, NewBotToken},
};

use super::{Answer, Api, Failure};
use crate::Token;

/// A token, where the server answers with nothing else.
#[derive(Deserialize)]
struct OnlyToken {
    token: String,
}

/// Where a server reaches somebody whose app is closed, and the keys to write to them.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PushAddress {
    /// The address, at whoever made the browser or phone.
    pub endpoint: String,
    /// The keys, which only the device and the server know.
    pub keys: PushKeys,
}

/// The keys of a [`PushAddress`], in base64 as browsers give them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushKeys {
    /// The public key.
    pub p256dh: String,
    /// The secret that goes with it.
    pub auth: String,
}

/// The key of the server, if it reaches anybody.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PushConfig {
    public_key: Option<String>,
}

#[derive(Serialize)]
struct Endpoint<'a> {
    endpoint: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    keys: Option<&'a PushKeys>,
}

const PUSH: &str = "/push/subscriptions";

impl Api {
    /// The key with which the server reaches whoever closed the app. `None` if it is turned
    /// off there.
    ///
    /// # Errors
    ///
    /// [`Failure::Unreadable`] if it is no key.
    pub async fn push_key(&self) -> Answer<Option<Vec<u8>>> {
        let config: PushConfig = self.get("/push/config").await?;
        let key = config.public_key.map(|key| URL_SAFE_NO_PAD.decode(key));
        key.transpose().map_err(|_| Failure::Unreadable)
    }

    /// Lets the server reach this address for as long as the session goes on.
    ///
    /// # Errors
    ///
    /// `validation_failed` for an address that the server must not ask, and `push_disabled`.
    pub async fn register_push(&self, address: &PushAddress) -> Answer<()> {
        let body = Endpoint {
            endpoint: &address.endpoint,
            keys: Some(&address.keys),
        };
        self.tell(Method::PUT, PUSH, Some(&body)).await
    }

    /// The server shall not reach this address any more.
    ///
    /// # Errors
    ///
    /// Only what can go wrong with every question.
    pub async fn forget_push(&self, endpoint: &str) -> Answer<()> {
        let body = Endpoint {
            endpoint,
            keys: None,
        };
        self.tell(Method::DELETE, PUSH, Some(&body)).await
    }

    /// Changes the own account and says how it is then.
    ///
    /// # Errors
    ///
    /// See `docs/systems/auth.md`, "Profile and settings".
    pub async fn change_account(&self, change: &ChangeAccount) -> Answer<User> {
        self.ask(Method::PATCH, "/users/@me", Some(change)).await
    }

    /// Changes the own password. Every session ends with it, and the new token is for this
    /// one to go on.
    ///
    /// # Errors
    ///
    /// `current_password_incorrect`, `password_too_short`, or `rate_limited` after many tries.
    pub async fn change_password(&self, change: &ChangePassword) -> Answer<Token> {
        let path = "/users/@me/change-password";
        let answer: OnlyToken = self.ask(Method::POST, path, Some(change)).await?;
        Ok(Token::new(answer.token))
    }

    /// Deletes the own account for good.
    ///
    /// # Errors
    ///
    /// `account_deletion_blocked_owned_spaces` while it owns spaces, and refused with a wrong
    /// name or password.
    pub async fn delete_account(&self, request: &DeleteAccount) -> Answer<()> {
        self.tell(Method::DELETE, "/users/@me", Some(request)).await
    }

    /// The own bots, the oldest first.
    ///
    /// # Errors
    ///
    /// Only what can go wrong with every question.
    pub async fn bots(&self) -> Answer<Vec<Bot>> {
        #[derive(Deserialize)]
        struct Bots {
            bots: Vec<Bot>,
        }
        let answer: Bots = self.get("/bots").await?;
        Ok(answer.bots)
    }

    /// Makes a bot. Its first token is never shown again.
    ///
    /// # Errors
    ///
    /// `bot_name_invalid`, `username_taken` or `bot_limit_reached`.
    pub async fn create_bot(&self, name: &str) -> Answer<NewBot> {
        self.ask(Method::POST, "/bots", Some(&Name { name })).await
    }

    /// Changes an own bot and says how it is then.
    ///
    /// # Errors
    ///
    /// See `docs/systems/bots.md`.
    pub async fn change_bot(&self, id: UserId, change: &ChangeBot) -> Answer<Bot> {
        #[derive(Deserialize)]
        struct Changed {
            bot: Bot,
        }
        let path = format!("/bots/{id}");
        let answer: Changed = self.ask(Method::PATCH, &path, Some(change)).await?;
        Ok(answer.bot)
    }

    /// Deletes an own bot for good.
    ///
    /// # Errors
    ///
    /// `bot_not_found` for one that is not there or somebody else's.
    pub async fn delete_bot(&self, id: UserId) -> Answer<()> {
        self.tell(Method::DELETE, &format!("/bots/{id}"), None::<&()>)
            .await
    }

    /// The spaces an own bot is in or could be added to.
    ///
    /// # Errors
    ///
    /// `bot_not_found` for one that is not there or somebody else's.
    pub async fn bot_spaces(&self, id: UserId) -> Answer<Vec<BotSpace>> {
        #[derive(Deserialize)]
        struct Spaces {
            spaces: Vec<BotSpace>,
        }
        let answer: Spaces = self.get(&format!("/bots/{id}/spaces")).await?;
        Ok(answer.spaces)
    }

    /// Adds a bot to a space. Without `permissions` it gets all it asks for that one may
    /// give.
    ///
    /// # Errors
    ///
    /// Refused without `MANAGE_SPACE`, and with permissions it does not ask for.
    pub async fn add_bot(
        &self,
        id: UserId,
        space: SpaceId,
        permissions: Option<Permissions>,
    ) -> Answer<()> {
        let request = AddBot {
            space_id: space.to_string(),
            permissions: permissions.map(|it| it.to_string()),
        };
        self.tell(Method::POST, &format!("/bots/{id}/spaces"), Some(&request))
            .await
    }

    /// Takes a bot out of a space.
    ///
    /// # Errors
    ///
    /// Refused if it is neither one's own nor in a space one manages.
    pub async fn remove_bot(&self, id: UserId, space: SpaceId) -> Answer<()> {
        let path = format!("/bots/{id}/spaces/{space}");
        self.tell(Method::DELETE, &path, None::<&()>).await
    }

    /// Ends every token of an own bot and gives the one that comes after them.
    ///
    /// # Errors
    ///
    /// `bot_not_found`, or `rate_limited` if it is done too often.
    pub async fn reset_bot_tokens(&self, id: UserId) -> Answer<String> {
        let path = format!("/bots/{id}/token");
        let answer: OnlyToken = self.ask(Method::POST, &path, None::<&()>).await?;
        Ok(answer.token)
    }

    /// The tokens of an own bot, without what they prove themselves with.
    ///
    /// # Errors
    ///
    /// `bot_not_found` for one that is not there or somebody else's.
    pub async fn bot_tokens(&self, id: UserId) -> Answer<BotTokens> {
        self.get(&format!("/bots/{id}/tokens")).await
    }

    /// Makes another token for an own bot. It is never shown again.
    ///
    /// # Errors
    ///
    /// `bot_token_limit_reached` or `bot_token_name_invalid`.
    pub async fn create_bot_token(&self, id: UserId, name: Option<&str>) -> Answer<NewBotToken> {
        let request = name.map(|name| Name { name });
        self.ask(
            Method::POST,
            &format!("/bots/{id}/tokens"),
            request.as_ref(),
        )
        .await
    }

    /// Ends one token of an own bot.
    ///
    /// # Errors
    ///
    /// `bot_token_not_found` if it ended already.
    pub async fn delete_bot_token(&self, id: UserId, token: &str) -> Answer<()> {
        let path = format!("/bots/{id}/tokens/{token}");
        self.tell(Method::DELETE, &path, None::<&()>).await
    }
}

/// What something new is called.
#[derive(Serialize)]
struct Name<'a> {
    name: &'a str,
}
