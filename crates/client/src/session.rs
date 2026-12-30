//! An account that is signed in: its connection, and the questions that follow from what
//! the server says.
//!
//! Whoever shows the [`World`] owns it and drives this:
//!
//! ```no_run
//! # use veyvox_client::{session::Session, world::World};
//! # async fn show(mut session: Session, now_ms: i64) {
//! let mut world: Option<World> = None;
//! while let Some(update) = session.next().await {
//!     let needs = update.apply(&mut world, now_ms);
//!     session.ask(needs);
//! }
//! // Signed out.
//! # }
//! ```

use std::{collections::BTreeSet, time::Duration};

use veyvox_domain::ids::{ConversationId, MessageId, SpaceId};
use veyvox_protocol::{
    ClientEvent, CreateMessage, DmChannel, Friend, FriendRequest, FullSpace, Message,
    NotificationSetting, PROTOCOL, Pins, ServerEvent,
};

use crate::{
    Token,
    api::{Answer, Api, Failure},
    connection::Notice,
    link::{Link, Speaker},
    reports::Trouble,
    tasks::{Movable, Tasks},
    time::{Instant, sleep, sleep_until},
    world::{Need, World, history::Window, outbox::Delivery},
};

/// Several changes at once, such as a moderator cleaning up, are one question.
const ASK_AFTER: Duration = Duration::from_millis(500);
const FIRST_RETRY: Duration = Duration::from_secs(1);
const LAST_RETRY: Duration = Duration::from_secs(30);

/// A signed-in account.
#[derive(Debug)]
pub struct Session {
    api: Api,
    link: Link,
    /// Requests that are on their way.
    asked: Tasks<Update>,
    /// Conversations of which it is to be asked how much is unread.
    to_count: BTreeSet<ConversationId>,
    count_at: Option<Instant>,
    is_online: bool,
    is_over: bool,
}

/// Something new, to be made part of the world.
#[derive(Debug)]
#[expect(missing_docs, reason = "the names say it")]
pub enum Update {
    /// Something the server said.
    Event(Box<ServerEvent>),
    /// Whether there is a connection now.
    Online(bool),
    /// The server and this client are too far apart in age.
    Incompatible,
    Space(Box<FullSpace>),
    /// It cannot be had.
    NoSpace(SpaceId),
    Conversations(Vec<DmChannel>),
    Friends(Vec<Friend>),
    Requests(Vec<FriendRequest>),
    NotificationSettings(Vec<NotificationSetting>),
    /// A part of a conversation, or `None` if it cannot be had.
    Messages(ConversationId, Window, Option<Vec<Message>>),
    /// What is pinned in a conversation, with the number of the question, or `None` if it
    /// cannot be had.
    Pins(ConversationId, u32, Option<Pins>),
    /// The same for what is bookmarked there.
    Bookmarked(ConversationId, u32, Option<Vec<MessageId>>),
    /// How sending the message with this `client_id` went.
    Sent(String, Answer<Box<Message>>),
    /// The server does not know this session any more.
    SignedOut,
    /// Nothing changed.
    Nothing,
}

impl Update {
    /// Makes it part of the world. What has to be asked because of it goes to
    /// [`Session::ask`]. `now_ms` is the time now, in milliseconds since 1970.
    #[must_use]
    pub fn apply(self, world: &mut Option<World>, now_ms: i64) -> Vec<Need> {
        if let Self::Event(event) = self {
            return match (*event, world) {
                (ServerEvent::Ready(ready), world) => {
                    let before = world.take();
                    let next = world.insert(World::new(*ready, now_ms));
                    before.map_or_default(|before| next.follow(before))
                }
                (event, Some(world)) => {
                    world.set_time(now_ms);
                    world.apply(event)
                }
                (_, None) => Vec::new(),
            };
        }

        let Some(world) = world else {
            return Vec::new();
        };
        world.set_time(now_ms);
        match self {
            Self::Space(space) => return world.space_loaded(*space),
            Self::NoSpace(id) => world.space_not_loaded(id),
            Self::Conversations(conversations) => {
                return world.conversations_loaded(conversations);
            }
            Self::Friends(friends) => world.friends_loaded(friends),
            Self::Requests(requests) => world.requests_loaded(requests),
            Self::NotificationSettings(settings) => world.notification_settings_loaded(settings),
            Self::Messages(id, window, answer) => world.messages_loaded(id, window, answer),
            Self::Pins(id, turn, pins) => world.pins_loaded(id, turn, pins),
            Self::Bookmarked(id, turn, messages) => world.bookmarked_loaded(id, turn, messages),
            Self::Sent(client_id, answer) => {
                return world.message_sent(&client_id, answer.map(|message| *message));
            }
            Self::Event(_)
            | Self::Online(_)
            | Self::Incompatible
            | Self::SignedOut
            | Self::Nothing => {}
        }
        Vec::new()
    }
}

impl Session {
    /// Connects. Needs a tokio runtime on a computer.
    #[must_use]
    pub fn start(http: reqwest::Client, api: &Api, token: Token) -> Self {
        Self {
            link: Link::open(http, api.origin().clone(), &token),
            api: api.signed_in(token),
            asked: Tasks::new(),
            to_count: BTreeSet::new(),
            count_at: None,
            is_online: false,
            is_over: false,
        }
    }

    /// Asks the server as this account.
    #[must_use]
    pub const fn api(&self) -> &Api {
        &self.api
    }

    /// Says things without waiting for an answer.
    #[must_use]
    pub fn speaker(&self) -> Speaker {
        self.link.speaker()
    }

    /// The next thing that happens. `None` after [`Update::SignedOut`]. Nothing is lost if
    /// it is not waited for to the end.
    pub async fn next(&mut self) -> Option<Update> {
        if self.is_over {
            return None;
        }
        loop {
            let count_at = self.count_at;
            tokio::select! {
                notice = self.link.next() => return Some(self.heard(notice?)),
                Some(update) = self.asked.next() => match update {
                    Update::Nothing => {}
                    update => {
                        self.is_over = matches!(update, Update::SignedOut);
                        return Some(update);
                    }
                },
                () = sleep_until(count_at.unwrap_or_else(Instant::now)), if count_at.is_some() => {
                    self.count();
                }
            }
        }
    }

    /// Asks the server what the world needs to know.
    pub fn ask(&mut self, needs: Vec<Need>) {
        for need in needs {
            match need {
                Need::Space(id) => {
                    self.load(
                        move |api| async move { api.space(id).await },
                        |space| Update::Space(Box::new(space)),
                        Update::NoSpace(id),
                    );
                }
                Need::Conversations => {
                    self.load(
                        |api| async move { api.conversations().await },
                        Update::Conversations,
                        Update::Nothing,
                    );
                }
                Need::Counts(ids) => {
                    self.to_count.extend(ids);
                    self.count_at
                        .get_or_insert_with(|| Instant::now() + ASK_AFTER);
                }
                Need::Messages { kind, id, window } => {
                    self.load(
                        move |api| async move { api.messages(kind, id, window).await },
                        move |messages| Update::Messages(id, window, Some(messages)),
                        Update::Messages(id, window, None),
                    );
                }
                Need::Pins { kind, id, turn } => self.load(
                    move |api| async move { api.pins(kind, id).await },
                    move |pins| Update::Pins(id, turn, Some(pins)),
                    Update::Pins(id, turn, None),
                ),
                Need::Bookmarked { kind, id, turn } => self.load(
                    move |api| async move { api.bookmarked(kind, id).await },
                    move |messages| Update::Bookmarked(id, turn, Some(messages)),
                    Update::Bookmarked(id, turn, None),
                ),
                Need::Say(event) => {
                    // If it is lost again, the next connection says it.
                    let _ = self.speaker().say(event);
                }
                Need::Send(delivery) => self.send(*delivery),
                Need::SignOut => {
                    self.asked.begin(async { Update::SignedOut });
                }
            }
        }
    }

    fn send(&mut self, Delivery { message, after }: Delivery) {
        let api = self.api.clone();
        self.asked.begin(async move {
            sleep(after).await;
            let request = CreateMessage {
                content: Some(message.content.clone()),
                attachments: message
                    .items()
                    .iter()
                    .flatten()
                    .map(ToString::to_string)
                    .collect(),
                reply_to_id: message.reply_to_id(),
                client_id: Some(message.client_id.clone()),
            };
            let answer = api
                .send_message(message.kind, message.conversation, &request)
                .await;
            if answer.as_ref().is_err_and(Failure::ends_session) {
                return Update::SignedOut;
            }
            Update::Sent(message.client_id, answer.map(Box::new))
        });
    }

    fn heard(&mut self, notice: Notice) -> Update {
        match notice {
            Notice::Event(event) => {
                match &*event {
                    ServerEvent::Error { error } => {
                        self.api.reports().tell(Trouble::Refused(error.code));
                    }
                    ServerEvent::Ready(_) => self.begin(),
                    // What could not be asked during the break.
                    ServerEvent::Resumed if !self.to_count.is_empty() => {
                        self.count_at = Some(Instant::now());
                    }
                    _ => {}
                }
                Update::Event(event)
            }
            Notice::Online(is_online) => {
                if self.is_online && !is_online {
                    self.api.reports().tell(Trouble::Offline);
                }
                self.is_online = is_online;
                Update::Online(is_online)
            }
            Notice::Incompatible => {
                self.api.reports().tell(Trouble::Incompatible);
                Update::Incompatible
            }
            Notice::Refused => {
                // Whether the session is over, or the server only had trouble.
                self.load(
                    |api| async move { api.me().await },
                    |_| Update::Nothing,
                    Update::Nothing,
                );
                Update::Nothing
            }
        }
    }

    /// A new session on the server: what was asked in the one before is out of date.
    fn begin(&mut self) {
        self.asked = Tasks::new();
        self.to_count.clear();
        self.count_at = None;
        self.load(
            |api| async move { api.friends().await },
            Update::Friends,
            Update::Nothing,
        );
        self.load(
            |api| async move { api.friend_requests().await },
            Update::Requests,
            Update::Nothing,
        );
        self.load(
            |api| async move { api.notification_settings().await },
            Update::NotificationSettings,
            Update::Nothing,
        );
        // A newer server can expect something else of a client. An older one says less, which
        // this client knows.
        self.load(
            |api| async move { api.instance_info().await },
            |info| match info.protocol {
                ..=PROTOCOL => Update::Nothing,
                _ => Update::Incompatible,
            },
            Update::Nothing,
        );
    }

    /// Asks in the background, again and again while the server cannot be reached.
    fn load<T, Asked>(
        &mut self,
        question: impl Fn(Api) -> Asked + Movable,
        found: impl FnOnce(T) -> Update + Movable,
        refused: Update,
    ) where
        T: Movable,
        Asked: Future<Output = Answer<T>> + Movable,
    {
        let api = self.api.clone();
        self.asked.begin(async move {
            let mut wait = FIRST_RETRY;
            loop {
                let failure = match question(api.clone()).await {
                    Ok(answer) => return found(answer),
                    Err(failure) => failure,
                };
                if failure.ends_session() {
                    return Update::SignedOut;
                }
                let Some(asked_to_wait) = failure.worth_repeating() else {
                    return refused;
                };
                sleep(asked_to_wait.max(wait)).await;
                wait = LAST_RETRY.min(wait * 2);
            }
        });
    }

    fn count(&mut self) {
        self.count_at = None;
        if !self.is_online {
            // They stay for when the session goes on. A new one brings every count.
            return;
        }
        let channel_ids = self.to_count.iter().copied().collect();
        if self
            .link
            .speaker()
            .say(ClientEvent::UnreadCount { channel_ids })
        {
            self.to_count.clear();
        }
    }
}
