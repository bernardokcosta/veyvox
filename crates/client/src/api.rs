//! Questions to the server that get an answer. See `docs/systems/api.md`.

mod account;
pub mod admin;
mod commands;
mod games;
mod people;
mod soundboard;
mod spaces;
mod stickers;

pub use account::{PushAddress, PushKeys};
pub use spaces::Scope;

use std::{collections::BTreeMap, pin::pin, time::Duration};

use futures_util::StreamExt as _;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use reqwest::{Method, RequestBuilder, Response};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use url::form_urlencoded;
use veyvox_domain::ids::{ConversationId, MessageId, SpaceId, UserId};
use veyvox_protocol::{
    AuthResponse, BookmarkKind, BookmarkPage, CreateMessage, DmChannel, ErrorCode, Friend,
    FriendRequest, FullSpace, GifAvailability, GifPage, InstanceInfo, InviteAnswer, LoginRequest,
    Message, NameAnswer, NotificationSetting, Pins, RegisterRequest, ServerTerms, Terms, User,
};

use crate::{
    Origin, Token, giphy,
    reports::{Reports, Trouble},
    world::history::{PAGE, Window},
};

pub use games::RoomPath;
pub use people::{FOUND_PAGE, Search};

/// How long an answer may take.
pub(crate) const PATIENCE: Duration = Duration::from_secs(30);

/// The same where the server itself has to fetch something or to look at all its files.
const SLOW_PATIENCE: Duration = Duration::from_mins(3);

/// How many moving pictures are asked for at once.
pub(crate) const GIF_PAGE: usize = 30;

/// Why there is no answer.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum Failure {
    /// The server said no.
    #[error("refused: {0:?}")]
    Refused(Refusal),
    /// It did not answer, or not in time. Whether it did what was asked is not known.
    #[error("the server cannot be reached")]
    Unreachable,
    /// What answered does not speak the language of a Veyvox server.
    #[error("the answer cannot be read")]
    Unreadable,
}

/// What a server says when it says no.
#[derive(Debug, Clone, PartialEq)]
pub struct Refusal {
    /// The HTTP status.
    pub status: u16,
    /// Why. `None` for a code this client does not know, or if something in front of
    /// the server answered.
    pub code: Option<ErrorCode>,
    /// Values that go with it.
    pub details: BTreeMap<String, Value>,
    /// Seconds until it is worth trying again.
    pub retry_after: Option<u64>,
}

impl Failure {
    /// Reads what somebody said who said no. `wait` is how long to wait, in seconds, if
    /// that came apart from the text.
    pub(crate) fn refused(status: u16, wait: Option<u64>, text: &[u8]) -> Self {
        Self::Refused(refused(status, wait, text))
    }

    /// Whether the session is over. Nothing else ends one.
    #[must_use]
    pub const fn ends_session(&self) -> bool {
        matches!(self, Self::Refused(Refusal { status: 401, .. }))
    }

    /// How long the server wants to be left alone, if it can be asked the same again.
    #[must_use]
    pub fn worth_repeating(&self) -> Option<Duration> {
        match self {
            Self::Unreachable => Some(Duration::ZERO),
            Self::Refused(refusal) if matches!(refusal.status, 408 | 429 | 500..) => {
                Some(Duration::from_secs(refusal.retry_after.unwrap_or_default()))
            }
            Self::Refused(_) | Self::Unreadable => None,
        }
    }

    /// The status of a refusal.
    const fn status(&self) -> Option<u16> {
        match self {
            Self::Refused(refusal) => Some(refusal.status),
            Self::Unreachable | Self::Unreadable => None,
        }
    }

    /// The code of a refusal.
    #[must_use]
    pub const fn code(&self) -> Option<ErrorCode> {
        match self {
            Self::Refused(refusal) => refusal.code,
            Self::Unreachable | Self::Unreadable => None,
        }
    }
}

/// An answer, or why there is none.
pub type Answer<T> = Result<T, Failure>;

/// What a conversation is. The server has other paths for each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A text channel of a space.
    Channel,
    /// A conversation of two, or a group.
    Direct,
}

impl Kind {
    /// The path of everything that belongs to a conversation.
    fn path(self, id: ConversationId) -> String {
        match self {
            Self::Channel => format!("/channels/{id}"),
            Self::Direct => format!("/dm/{id}"),
        }
    }

    /// What the server calls it where messages are bookmarked.
    #[must_use]
    pub const fn bookmarks(self) -> BookmarkKind {
        match self {
            Self::Channel => BookmarkKind::Channel,
            Self::Direct => BookmarkKind::Dm,
        }
    }

    /// The path of one message.
    fn message(self, id: MessageId) -> String {
        match self {
            Self::Channel => format!("/messages/{id}"),
            Self::Direct => format!("/dm/messages/{id}"),
        }
    }
}

/// One server, asked by one account or by nobody yet.
#[derive(Debug, Clone)]
pub struct Api {
    http: reqwest::Client,
    origin: Origin,
    token: Option<Token>,
    reports: Reports,
}

impl PartialEq for Api {
    /// The same server, asked by the same account.
    fn eq(&self, other: &Self) -> bool {
        self.origin == other.origin && self.token == other.token
    }
}

impl Api {
    /// Asks a server without being signed in.
    #[must_use]
    pub fn new(http: reqwest::Client, origin: Origin) -> Self {
        Self {
            reports: Reports::new(http.clone(), origin.clone()),
            http,
            origin,
            token: None,
        }
    }

    /// Asks the same server as somebody.
    #[must_use]
    pub fn signed_in(&self, token: Token) -> Self {
        Self {
            token: Some(token),
            ..self.clone()
        }
    }

    /// The server.
    #[must_use]
    pub const fn origin(&self) -> &Origin {
        &self.origin
    }

    /// Where to tell what goes wrong.
    #[must_use]
    pub const fn reports(&self) -> &Reports {
        &self.reports
    }

    /// What anybody may know about the server.
    ///
    /// # Errors
    ///
    /// [`Failure::Unreadable`] if something else than a Veyvox server answers.
    pub async fn instance_info(&self) -> Answer<InstanceInfo> {
        self.get("/instance/info").await
    }

    /// The terms that the server has besides those of Veyvox.
    ///
    /// # Errors
    ///
    /// Servers from before there were any do not know the way.
    pub async fn server_terms(&self) -> Answer<ServerTerms> {
        self.get("/instance/terms").await
    }

    /// Lets the server know that this account agreed to the terms.
    ///
    /// # Errors
    ///
    /// `terms_changed` if it has others by now.
    pub async fn accept_terms(&self, terms: Terms) -> Answer<()> {
        self.tell(Method::PUT, "/users/@me/terms", Some(&terms))
            .await
    }

    /// Signs in.
    ///
    /// # Errors
    ///
    /// `invalid_credentials` for a wrong name or password.
    pub async fn login(&self, request: &LoginRequest) -> Answer<AuthResponse> {
        self.ask(Method::POST, "/auth/login", Some(request)).await
    }

    /// Signs up.
    ///
    /// # Errors
    ///
    /// See `docs/systems/auth.md`, "Signing up".
    pub async fn register(&self, request: &RegisterRequest) -> Answer<AuthResponse> {
        self.ask(Method::POST, "/auth/register", Some(request))
            .await
    }

    /// Whether a name can be signed up with.
    ///
    /// # Errors
    ///
    /// `registration_closed` where nobody can sign up without an invite.
    pub async fn check_name(&self, name: &str) -> Answer<NameAnswer> {
        self.get(&with("/auth/check-username", "username", name))
            .await
    }

    /// Whether an invite to sign up works.
    ///
    /// # Errors
    ///
    /// See [`Failure`].
    pub async fn check_invite(&self, token: &str) -> Answer<InviteAnswer> {
        self.get(&with("/auth/check-invite", "token", token)).await
    }

    /// Takes a direct conversation off the list, until somebody writes in it.
    ///
    /// # Errors
    ///
    /// See [`Failure`].
    pub async fn close_conversation(&self, id: ConversationId) -> Answer<()> {
        self.tell(Method::DELETE, &format!("/dm/{id}"), None::<&()>)
            .await
    }

    /// The own account.
    ///
    /// # Errors
    ///
    /// 401 if the session is over.
    pub async fn me(&self) -> Answer<User> {
        self.get("/users/@me").await
    }

    /// A space with everything in it that one sees.
    ///
    /// # Errors
    ///
    /// Refused for whoever is not in it.
    pub async fn space(&self, id: SpaceId) -> Answer<FullSpace> {
        self.get(&format!("/spaces/{id}")).await
    }

    /// The open conversations.
    ///
    /// # Errors
    ///
    /// Only what can go wrong with every question.
    pub async fn conversations(&self) -> Answer<Vec<DmChannel>> {
        self.get("/dm").await
    }

    /// Everybody one is friends with.
    ///
    /// # Errors
    ///
    /// Only what can go wrong with every question.
    pub async fn friends(&self) -> Answer<Vec<Friend>> {
        self.get("/social/friends").await
    }

    /// Who wants to be a friend, and whom one asked.
    ///
    /// # Errors
    ///
    /// Only what can go wrong with every question.
    pub async fn friend_requests(&self) -> Answer<Vec<FriendRequest>> {
        self.get("/social/requests").await
    }

    /// What one wants to be told about.
    ///
    /// # Errors
    ///
    /// Only what can go wrong with every question.
    pub async fn notification_settings(&self) -> Answer<Vec<NotificationSetting>> {
        #[derive(Deserialize)]
        struct Settings {
            settings: Vec<NotificationSetting>,
        }
        let answer: Settings = self.get("/users/@me/notification-settings").await?;
        Ok(answer.settings)
    }

    /// A part of a conversation, oldest first.
    ///
    /// # Errors
    ///
    /// `message_not_found` for [`Window::Around`] a message that is not there.
    pub async fn messages(
        &self,
        kind: Kind,
        id: ConversationId,
        window: Window,
    ) -> Answer<Vec<Message>> {
        let path = kind.path(id);
        self.get(&match window {
            Window::Newest => format!("{path}/messages?limit={PAGE}"),
            Window::Before(id) => format!("{path}/messages?limit={PAGE}&before={id}"),
            Window::After(id) => format!("{path}/messages?limit={PAGE}&after={id}"),
            Window::Around(id) => format!("{path}/messages/around?limit={PAGE}&messageId={id}"),
        })
        .await
    }

    /// Sends a message. With a `client_id` it can be repeated until there is an answer.
    ///
    /// # Errors
    ///
    /// See `docs/systems/api.md`, "Messages".
    pub async fn send_message(
        &self,
        kind: Kind,
        id: ConversationId,
        message: &CreateMessage,
    ) -> Answer<Message> {
        let path = format!("{}/messages", kind.path(id));
        self.ask(Method::POST, &path, Some(message)).await
    }

    /// Changes the text of an own message.
    ///
    /// # Errors
    ///
    /// See `docs/systems/api.md`, "Messages".
    pub async fn edit_message(&self, kind: Kind, id: MessageId, content: &str) -> Answer<()> {
        #[derive(Serialize)]
        struct Edit<'a> {
            content: &'a str,
        }
        let edit = Edit { content };
        self.tell(Method::PATCH, &kind.message(id), Some(&edit))
            .await
    }

    /// Deletes a message.
    ///
    /// # Errors
    ///
    /// Refused if it is somebody else's, without `MANAGE_MESSAGES`.
    pub async fn delete_message(&self, kind: Kind, id: MessageId) -> Answer<()> {
        self.tell(Method::DELETE, &kind.message(id), None::<&()>)
            .await
    }

    /// Reacts to a message, or takes the own reaction back.
    ///
    /// # Errors
    ///
    /// Refused without `ADD_REACTIONS`.
    pub async fn react(&self, id: MessageId, emoji: &str, is_there: bool) -> Answer<()> {
        let method = if is_there {
            Method::PUT
        } else {
            Method::DELETE
        };
        let emoji = utf8_percent_encode(emoji, NON_ALPHANUMERIC);
        self.tell(
            method,
            &format!("/messages/{id}/reactions/{emoji}"),
            None::<&()>,
        )
        .await
    }

    /// What is pinned in a conversation.
    ///
    /// # Errors
    ///
    /// Refused for whoever cannot read it.
    pub async fn pins(&self, kind: Kind, id: ConversationId) -> Answer<Pins> {
        self.get(&format!("{}/pins", kind.path(id))).await
    }

    /// Pins a message for everybody in the conversation.
    ///
    /// # Errors
    ///
    /// `pin_limit_reached`, or refused without `MANAGE_MESSAGES`.
    pub async fn pin(&self, kind: Kind, id: ConversationId, message: MessageId) -> Answer<()> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct NewPin {
            message_id: MessageId,
        }
        let pin = NewPin {
            message_id: message,
        };
        let path = format!("{}/pins", kind.path(id));
        self.tell(Method::POST, &path, Some(&pin)).await
    }

    /// Takes a pin away.
    ///
    /// # Errors
    ///
    /// Refused if somebody else pinned it, without `MANAGE_MESSAGES`.
    pub async fn unpin(&self, kind: Kind, id: ConversationId, message: MessageId) -> Answer<()> {
        let path = format!("{}/pins/{message}", kind.path(id));
        self.tell(Method::DELETE, &path, None::<&()>).await
    }

    /// Says that the pins up to this time were seen.
    ///
    /// # Errors
    ///
    /// Only what can go wrong with every question.
    pub async fn see_pins(&self, kind: Kind, id: ConversationId, seen_at: i64) -> Answer<()> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Seen {
            seen_at: i64,
        }
        let path = format!("{}/pins/ack", kind.path(id));
        self.tell(Method::POST, &path, Some(&Seen { seen_at }))
            .await
    }

    /// Which messages of a conversation one bookmarked.
    ///
    /// # Errors
    ///
    /// Only what can go wrong with every question.
    pub async fn bookmarked(&self, kind: Kind, id: ConversationId) -> Answer<Vec<MessageId>> {
        let kind = kind.bookmarks().as_str();
        self.get(&format!("/bookmarks/keys?kind={kind}&channelId={id}"))
            .await
    }

    /// The own bookmarks, newest first. `cursor` is from the page before.
    ///
    /// # Errors
    ///
    /// Only what can go wrong with every question.
    pub async fn bookmarks(&self, cursor: Option<&str>) -> Answer<BookmarkPage> {
        let path = cursor.map_or_else(
            || "/bookmarks".to_owned(),
            |cursor| with("/bookmarks", "cursor", cursor),
        );
        self.get(&path).await
    }

    /// Bookmarks a message, or deletes the bookmark.
    ///
    /// # Errors
    ///
    /// `message_not_found` for one that is not there or cannot be read.
    pub async fn bookmark(&self, kind: BookmarkKind, id: MessageId, is_there: bool) -> Answer<()> {
        let method = if is_there {
            Method::PUT
        } else {
            Method::DELETE
        };
        let path = format!("/bookmarks/{}/{id}", kind.as_str());
        self.tell(method, &path, None::<&()>).await
    }

    /// Which searches for moving pictures there are.
    ///
    /// # Errors
    ///
    /// Only what can go wrong with every question.
    pub async fn gif_availability(&self) -> Answer<GifAvailability> {
        self.get("/gif/enabled").await
    }

    /// Looks for moving pictures, or without words for what others look for. `page` is
    /// from the answer before.
    ///
    /// # Errors
    ///
    /// `rate_limited`.
    pub async fn gifs(&self, words: &str, page: Option<&str>) -> Answer<GifPage> {
        let mut query = form_urlencoded::Serializer::new(String::new());
        query.append_pair("limit", &GIF_PAGE.to_string());
        if let Some(page) = page {
            query.append_pair("pos", page);
        }
        let words = words.trim();
        let path = if words.is_empty() {
            "/gif/trending"
        } else {
            query.append_pair("q", words);
            "/gif/search"
        };
        self.get(&format!("{path}?{}", query.finish())).await
    }

    /// The same from GIPHY, which wants to be asked by the client itself.
    ///
    /// # Errors
    ///
    /// Only what can go wrong with every question.
    pub async fn giphy(
        &self,
        key: &str,
        words: &str,
        page: Option<&str>,
        language: &str,
    ) -> Answer<GifPage> {
        giphy::gifs(&self.http, key, words, page, language).await
    }

    /// Leaves a group.
    ///
    /// # Errors
    ///
    /// Only what can go wrong with every question.
    pub async fn leave_group(&self, id: ConversationId) -> Answer<()> {
        let path = format!("{}/members", Kind::Direct.path(id));
        self.tell(Method::DELETE, &path, None::<&()>).await
    }

    /// Is no longer friends with somebody.
    ///
    /// # Errors
    ///
    /// Only what can go wrong with every question.
    pub async fn remove_friend(&self, id: UserId) -> Answer<()> {
        let path = format!("/social/friends/{id}");
        self.tell(Method::DELETE, &path, None::<&()>).await
    }

    /// What shows who asks.
    #[cfg(target_arch = "wasm32")]
    pub(crate) const fn token(&self) -> Option<&Token> {
        self.token.as_ref()
    }

    /// A question to the server from whoever is signed in.
    pub(crate) fn request(&self, method: Method, path: &str) -> RequestBuilder {
        let address = self.origin.at(&format!("/api{path}"));
        let request = self.http.request(method, address);
        match &self.token {
            Some(token) => request.bearer_auth(token.reveal()),
            None => request,
        }
    }

    /// The answer, if it is not a no.
    pub(crate) async fn answered(request: RequestBuilder) -> Answer<Response> {
        let answer = request.send().await.map_err(|error| unreachable(&error))?;
        if answer.status().is_success() {
            Ok(answer)
        } else {
            Err(refusal(answer).await)
        }
    }

    /// The same for a question of this server's API. Its failure is reported.
    async fn asked(&self, method: Method, path: &str, request: RequestBuilder) -> Answer<Response> {
        let answer = Self::answered(request).await;
        if let Err(failure) = &answer {
            self.reports.tell(Trouble::Request {
                method,
                path: path.to_owned(),
                status: failure.status(),
                code: failure.code(),
            });
        }
        answer
    }

    async fn get<T: DeserializeOwned>(&self, path: &str) -> Answer<T> {
        self.ask(Method::GET, path, None::<&()>).await
    }

    /// Asks for something to be done, where the answer says nothing new or is empty.
    async fn tell<B>(&self, method: Method, path: &str, body: Option<&B>) -> Answer<()>
    where
        B: Serialize + ?Sized,
    {
        let request = self.asking(PATIENCE, method.clone(), path, body);
        let answer = self.asked(method, path, request).await?;
        // To its end, so that the connection can be used again.
        answer.bytes().await.map_err(|error| unreachable(&error))?;
        Ok(())
    }

    async fn ask<B, T>(&self, method: Method, path: &str, body: Option<&B>) -> Answer<T>
    where
        B: Serialize + ?Sized,
        T: DeserializeOwned,
    {
        self.ask_within(PATIENCE, method, path, body).await
    }

    /// Asks something that can take longer than other questions.
    async fn ask_within<B, T>(
        &self,
        patience: Duration,
        method: Method,
        path: &str,
        body: Option<&B>,
    ) -> Answer<T>
    where
        B: Serialize + ?Sized,
        T: DeserializeOwned,
    {
        let request = self.asking(patience, method.clone(), path, body);
        let answer = self.asked(method, path, request).await?;
        let text = answer.bytes().await.map_err(|error| unreachable(&error))?;
        serde_json::from_slice(&text).map_err(|error| {
            tracing::warn!(path, %error, "an answer cannot be read");
            Failure::Unreadable
        })
    }

    fn asking<B>(
        &self,
        patience: Duration,
        method: Method,
        path: &str,
        body: Option<&B>,
    ) -> RequestBuilder
    where
        B: Serialize + ?Sized,
    {
        let request = self.request(method, path).timeout(patience);
        match body {
            Some(body) => request.json(body),
            None => request,
        }
    }
}

/// Why an answer was not read to its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NotRead {
    BrokenOff,
    TooLarge,
}

/// Reads an answer and stops where it gets too large, whatever its server said before.
pub(crate) async fn read(answer: Response, most: u64) -> Result<Vec<u8>, NotRead> {
    let mut pieces = pin!(answer.bytes_stream());
    let mut all = Vec::new();
    while let Some(piece) = pieces.next().await {
        let piece = piece.map_err(|_| NotRead::BrokenOff)?;
        if (all.len() + piece.len()) as u64 > most {
            return Err(NotRead::TooLarge);
        }
        all.extend_from_slice(&piece);
    }
    Ok(all)
}

/// A path with a question, whatever characters are in it.
fn with(path: &str, name: &str, value: &str) -> String {
    let query = form_urlencoded::Serializer::new(String::new())
        .append_pair(name, value)
        .finish();
    format!("{path}?{query}")
}

fn unreachable(error: &reqwest::Error) -> Failure {
    tracing::info!(error = error as &dyn std::error::Error, "no answer");
    Failure::Unreachable
}

async fn refusal(answer: Response) -> Failure {
    let status = answer.status().as_u16();
    let wait = answer
        .headers()
        .get("retry-after")
        .and_then(|value| value.to_str().ok()?.parse().ok());
    let text = answer.bytes().await.unwrap_or_default();
    Failure::refused(status, wait, &text)
}

fn refused(status: u16, wait: Option<u64>, text: &[u8]) -> Refusal {
    /// Like `ErrorBody`, but every field can be missing: a proxy in front of the server
    /// answers with a page of its own, and a newer server with a code of its own.
    #[derive(Default, Deserialize)]
    #[serde(rename_all = "camelCase", default)]
    struct Body {
        code: Value,
        details: Option<BTreeMap<String, Value>>,
        retry_after: Option<u64>,
    }

    let body: Body = serde_json::from_slice(text).unwrap_or_default();
    Refusal {
        status,
        code: serde_json::from_value(body.code).ok(),
        details: body.details.unwrap_or_default(),
        retry_after: body.retry_after.or(wait),
    }
}
