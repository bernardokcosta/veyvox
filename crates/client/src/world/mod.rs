//! What an account knows of its server: everything `ready` said, and every change after
//! it. A [`World`] is the only place where that is kept, and reads no clock, disk or
//! network: what has to be asked comes back as a [`Need`].

pub(crate) mod activities;
pub mod alerts;
pub mod arrangement;
pub mod calls;
pub mod channel_order;
#[cfg(any(test, feature = "fixtures"))]
pub mod fixtures;
pub mod history;
mod instance;
pub mod kept;
pub mod outbox;
pub mod people;
pub mod rail;
pub mod ranks;
pub mod spaces;
mod talk;
pub mod typing;
pub mod unread;
mod whispers;

#[cfg(test)]
mod space_tests;
#[cfg(test)]
mod talk_tests;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use veyvox_domain::{
    ids::{ConversationId, ItemId, MessageId, SpaceId, UserId},
    mentions::{Mentions, Reader, RoleMention},
};
use veyvox_protocol::{
    Activity, Author, AuthorId, Channel, ChannelKind, ClientEvent, DmChannel, DmPreview, Friend,
    FriendRequest, FullSpace, Message, MessageKind, NotificationSetting, PreviewAttachment, Ready,
    ServerEvent, SpaceFolder, SpaceLayout, Status, SystemEvent, User, VoiceAction,
};

use self::{
    calls::{Calls, Restricted, Restriction, Ring},
    history::{Change, Histories, Window},
    instance::Instance,
    kept::Kept,
    outbox::{Delivery, Outbox},
    spaces::JoinedSpace,
    typing::Typing,
    unread::Unread,
    whispers::Whispers,
};
use crate::api::Kind;

/// More changes than this to a space while it loads, and it is loaded again.
const MAX_LATER: usize = 1000;

/// Something only the server can tell. Whoever drives the world asks for it.
#[derive(Debug, Clone, PartialEq)]
pub enum Need {
    /// Load the space and give it to [`World::space_loaded`]: roles, members, or what
    /// one may do there are different.
    Space(SpaceId),
    /// Load the open conversations and give them to [`World::conversations_loaded`].
    Conversations,
    /// Ask how much is unread there, with `unread_count`.
    Counts(Vec<ConversationId>),
    /// Load a part of a conversation and give it to [`World::messages_loaded`].
    Messages {
        /// What the conversation is.
        kind: Kind,
        /// Its id.
        id: ConversationId,
        /// Which part.
        window: Window,
    },
    /// Load what is pinned there and give it to [`World::pins_loaded`] with the `turn`.
    Pins {
        /// What the conversation is.
        kind: Kind,
        /// Its id.
        id: ConversationId,
        /// The number of the question.
        turn: u32,
    },
    /// Load which messages are bookmarked there and give them to
    /// [`World::bookmarked_loaded`] with the `turn`.
    Bookmarked {
        /// What the conversation is.
        kind: Kind,
        /// Its id.
        id: ConversationId,
        /// The number of the question.
        turn: u32,
    },
    /// Say what the server may not have heard, because a connection broke.
    Say(ClientEvent),
    /// Send a message and tell [`World::message_sent`].
    Send(Box<Delivery>),
    /// The account is gone: sign out.
    SignOut,
}

/// Everything known of the server, as one account sees it.
#[derive(Debug, Clone)]
pub struct World {
    me: User,
    /// Everybody known, by their id. Nobody is anywhere else with their name or status,
    /// so nobody can have two.
    people: HashMap<UserId, User>,
    activities: BTreeMap<UserId, Vec<Activity>>,
    spaces: BTreeMap<SpaceId, JoinedSpace>,
    /// In which space each channel is.
    homes: HashMap<ConversationId, SpaceId>,
    /// Changes to spaces that are being loaded, to make them again on what arrives.
    later: BTreeMap<SpaceId, Vec<ServerEvent>>,
    /// The last change to the members, channels or roles of each space.
    turns: BTreeMap<SpaceId, i64>,
    /// Counts these changes on from when the session began, so that no other session has
    /// the same numbers.
    turn: i64,
    conversations: BTreeMap<ConversationId, Conversation>,
    sidebar: Sidebar,
    unread: Unread,
    histories: Histories,
    kept: Kept,
    outbox: Outbox,
    typing: Typing,
    whispers: Whispers,
    now_ms: i64,
    calls: Calls,
    friends: BTreeMap<UserId, i64>,
    requests: BTreeMap<ItemId, FriendRequest>,
    notifications: HashMap<(SpaceId, Option<ConversationId>), NotificationSetting>,
    instance: Instance,
    began_ms: i64,
    /// How often somebody asked to be let into a space since the session began.
    askings: BTreeMap<SpaceId, u32>,
}

/// A direct conversation. Who the people are is in [`World::person`].
#[derive(Debug, Clone, PartialEq)]
pub struct Conversation {
    /// Its id.
    pub id: ConversationId,
    /// Whose group it is. `None` for a conversation of two.
    pub owner_id: Option<UserId>,
    /// Who is in it.
    pub members: Vec<UserId>,
    /// The name somebody gave the group.
    pub name: Option<String>,
    /// The picture somebody gave it.
    pub icon: Option<String>,
    /// When it began.
    pub created_at: i64,
    /// Its newest message.
    pub last_message: Option<DmPreview>,
}

/// How somebody arranged their sidebar.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sidebar {
    /// The order of spaces and folders, if they ever changed it.
    pub layout: Option<SpaceLayout>,
    /// Spaces that are put together.
    pub folders: Vec<SpaceFolder>,
    /// Conversations that stay between the spaces.
    pub conversations: Vec<ConversationId>,
    /// When the layout was last changed.
    updated_at: i64,
}

impl World {
    /// The world at the start of a session, at that time in milliseconds since 1970.
    #[must_use]
    pub fn new(ready: Ready, now_ms: i64) -> Self {
        let mut world = Self {
            people: HashMap::from([(ready.user.id, public(ready.user.clone()))]),
            activities: ready
                .user_activities
                .into_iter()
                .map(|(id, activities)| (id, activities::anchored(activities, &[], now_ms)))
                .collect(),
            spaces: BTreeMap::new(),
            homes: HashMap::new(),
            later: BTreeMap::new(),
            turns: BTreeMap::new(),
            turn: now_ms,
            conversations: BTreeMap::new(),
            sidebar: Sidebar {
                layout: ready.space_layout,
                folders: ready.folders,
                conversations: ready.sidebar_dms,
                updated_at: ready.layout_updated_at.unwrap_or_default(),
            },
            unread: Unread::default(),
            histories: Histories::default(),
            kept: Kept::default(),
            outbox: Outbox::default(),
            typing: Typing::default(),
            whispers: Whispers::default(),
            now_ms,
            calls: Calls::new(ready.voice, &ready.active_calls, ready.user.id, now_ms),
            friends: BTreeMap::new(),
            requests: BTreeMap::new(),
            notifications: HashMap::new(),
            instance: Instance::new(ready.supports_games, ready.terms),
            began_ms: now_ms,
            askings: BTreeMap::new(),
            me: ready.user,
        };
        for space in ready.spaces {
            world.put_space(space);
        }
        for conversation in ready.dm_channels {
            world.put_conversation(conversation);
        }

        let channels = world
            .spaces
            .values()
            .flat_map(|space| space.channels.values())
            .filter(|channel| channel.kind == ChannelKind::Text)
            .filter_map(|channel| Some((channel.id, channel.last_message_id??)));
        let conversations = world
            .conversations
            .values()
            .filter_map(|it| Some((it.id, it.last_message.as_ref()?.id)));
        world.unread = Unread::new(
            &ready.read_states,
            channels.chain(conversations),
            &ready.unread_counts,
            &ready.unread_mention_counts,
        );
        world
    }

    /// Says how late it is, in milliseconds since 1970, before something is changed.
    pub const fn set_time(&mut self, now_ms: i64) {
        self.now_ms = now_ms;
        self.calls.now_ms = now_ms;
    }

    /// When this session began, in milliseconds since 1970. After a short break it goes on,
    /// and only a new one can have missed what no event says.
    #[must_use]
    pub const fn began_ms(&self) -> i64 {
        self.began_ms
    }

    /// The own account.
    #[must_use]
    pub const fn me(&self) -> &User {
        &self.me
    }

    /// Somebody known.
    #[must_use]
    pub fn person(&self, id: UserId) -> Option<&User> {
        self.people.get(&id)
    }

    /// What somebody is doing.
    #[must_use]
    pub fn activities(&self, id: UserId) -> &[Activity] {
        self.activities.get(&id).map_or(&[], Vec::as_slice)
    }

    /// The spaces one is in, by age.
    pub fn spaces(&self) -> impl Iterator<Item = &JoinedSpace> {
        self.spaces.values()
    }

    /// One of them.
    #[must_use]
    pub fn space(&self, id: SpaceId) -> Option<&JoinedSpace> {
        self.spaces.get(&id)
    }

    /// Another number after every change to the members, channels or roles of a space. What
    /// the server worked out from them, such as who sees a channel, can be different then.
    #[must_use]
    pub fn turn_of(&self, id: SpaceId) -> Option<i64> {
        self.turns.get(&id).copied()
    }

    fn count_change(&mut self, id: SpaceId) {
        self.turn += 1;
        self.turns.insert(id, self.turn);
    }

    /// A channel and its space.
    #[must_use]
    pub fn channel(&self, id: ConversationId) -> Option<(&JoinedSpace, &Channel)> {
        let space = self.spaces.get(self.homes.get(&id)?)?;
        Some((space, space.channels.get(&id)?))
    }

    /// An open conversation.
    #[must_use]
    pub fn conversation(&self, id: ConversationId) -> Option<&Conversation> {
        self.conversations.get(&id)
    }

    /// The open conversations as the list shows them: what is unread first, and the
    /// newest first. The one that is open counts as read.
    #[must_use]
    pub fn conversations(&self, open: Option<ConversationId>) -> Vec<&Conversation> {
        let mut rows: Vec<_> = self.conversations.values().collect();
        rows.sort_by_key(|it| {
            let is_waiting = Some(it.id) != open && self.unread.is_unread(it.id);
            let last = it.last_message.as_ref();
            let time = last.map_or(it.created_at, |message| message.created_at);
            std::cmp::Reverse((is_waiting, time, it.id))
        });
        rows
    }

    /// How the sidebar is arranged.
    #[must_use]
    pub const fn sidebar(&self) -> &Sidebar {
        &self.sidebar
    }

    /// What is still to be read.
    #[must_use]
    pub const fn unread(&self) -> &Unread {
        &self.unread
    }

    /// Who is in which call.
    #[must_use]
    pub const fn calls(&self) -> &Calls {
        &self.calls
    }

    /// This client goes from one call to another, which the server will say too. Nobody waits
    /// for that to see it.
    pub fn seat_moved(&mut self, from: Option<ConversationId>, to: Option<ConversationId>) {
        let me = self.me.id;
        if let Some(from) = from {
            let space = self.homes.get(&from).copied();
            self.calls.leave(from, me, space);
        }
        if let Some(to) = to {
            self.calls.join(to, me, None);
        }
    }

    /// A call that rang here was answered or declined.
    pub fn ring_ended(&mut self, id: ConversationId) {
        self.calls.stop_ringing(id);
    }

    /// The own friends and since when they are.
    pub fn friends(&self) -> impl Iterator<Item = (&User, i64)> {
        self.friends
            .iter()
            .filter_map(|(id, since)| Some((self.people.get(id)?, *since)))
    }

    /// Who wants to be a friend, and whom one asked.
    pub fn requests(&self) -> impl Iterator<Item = &FriendRequest> {
        self.requests.values()
    }

    /// What one wants to be told about a space, or about one of its channels.
    #[must_use]
    pub fn notification_setting(
        &self,
        space_id: SpaceId,
        channel_id: Option<ConversationId>,
    ) -> Option<&NotificationSetting> {
        self.notifications.get(&(space_id, channel_id))
    }

    /// A number that grows when somebody asks to be let into a space, for whoever shows
    /// the list of those.
    #[must_use]
    pub fn askings(&self, id: SpaceId) -> u32 {
        self.askings.get(&id).copied().unwrap_or_default()
    }

    /// One made or entered a space, and this is all of it.
    pub fn space_joined(&mut self, space: FullSpace) -> Vec<Need> {
        self.later.entry(space.space.id).or_default();
        self.space_loaded(space)
    }

    /// A space that was asked for with [`Need::Space`] arrived.
    pub fn space_loaded(&mut self, space: FullSpace) -> Vec<Need> {
        let id = space.space.id;
        let later = self.later.remove(&id);
        if later.is_none() && !self.spaces.contains_key(&id) {
            // One is out of it meanwhile.
            return Vec::new();
        }

        let before = self.put_space(space);
        let mut needs = Vec::new();
        // The answer can be older than these. Making a change twice changes nothing.
        for event in later.into_iter().flatten() {
            needs.extend(self.apply(event));
        }
        let shown = self.spaces.get(&id).map(|space| &space.channels);
        let appeared = shown
            .into_iter()
            .flat_map(BTreeMap::keys)
            .filter(|channel| !before.contains(channel))
            .copied()
            .collect();
        needs.extend(counts(appeared));
        needs
    }

    /// A space that was asked for did not arrive and will not be asked for again.
    pub fn space_not_loaded(&mut self, id: SpaceId) {
        self.later.remove(&id);
    }

    /// What the server answered when somebody opened a conversation. It can be ahead of the
    /// event that says the same.
    pub fn conversation_opened(&mut self, conversation: DmChannel) -> Vec<Need> {
        let id = conversation.id;
        let is_new = !self.conversations.contains_key(&id);
        self.put_conversation(conversation);
        if is_new { counts(vec![id]) } else { Vec::new() }
    }

    /// Somebody the server was asked about. Whoever is known already stays as they are.
    pub fn person_met(&mut self, user: User) {
        if self.person(user.id).is_none() {
            self.meet(user);
        }
    }

    /// The open conversations that were asked for arrived.
    pub fn conversations_loaded(&mut self, conversations: Vec<DmChannel>) -> Vec<Need> {
        let appeared = conversations
            .iter()
            .map(|it| it.id)
            .filter(|id| !self.conversations.contains_key(id))
            .collect();
        for conversation in conversations {
            self.put_conversation(conversation);
        }
        counts(appeared)
    }

    /// The own friends, all of them.
    pub fn friends_loaded(&mut self, friends: Vec<Friend>) {
        self.friends.clear();
        for friend in friends {
            self.put_friend(friend);
        }
    }

    /// Everybody who asked or was asked, all of them.
    pub fn requests_loaded(&mut self, requests: Vec<FriendRequest>) {
        self.requests.clear();
        for request in requests {
            self.put_request(request);
        }
    }

    /// What one wants to be told about, all of it.
    pub fn notification_settings_loaded(&mut self, settings: Vec<NotificationSetting>) {
        self.notifications = settings
            .into_iter()
            .map(|setting| ((setting.space_id, setting.channel_id), setting))
            .collect();
    }

    /// Makes a change the server told. A new `ready` starts another world instead.
    pub fn apply(&mut self, event: ServerEvent) -> Vec<Need> {
        if let Some(id) = changed_space(&event) {
            self.count_change(id);
            if let Some(later) = self.later.get_mut(&id) {
                if later.len() < MAX_LATER {
                    later.push(event.clone());
                } else {
                    *later = vec![ServerEvent::SpaceAccessChanged { space_id: id }];
                }
            }
        }

        match event {
            ServerEvent::MessageCreated { message }
            | ServerEvent::DmMessageCreated { message }
            | ServerEvent::ChannelPoke { message } => {
                return self.arrived(message);
            }
            ServerEvent::MessageUpdated { message } | ServerEvent::DmMessageUpdated { message } => {
                return self.edited(message);
            }
            ServerEvent::MessageDeleted {
                message_id,
                channel_id: id,
            }
            | ServerEvent::DmMessageDeleted {
                message_id,
                dm_channel_id: id,
            } => return self.deleted(id, message_id),
            ServerEvent::ChannelUnreadCount {
                counts,
                mention_counts,
            } => self.unread.count(&counts, mention_counts.as_ref()),
            // The session goes on, without what was said while the connection broke.
            ServerEvent::Resumed => return self.unread.untold().map(Need::Say).collect(),
            ServerEvent::ChannelAck {
                channel_id,
                message_id,
            } => self.unread.read(channel_id, message_id),
            ServerEvent::MarkUnread {
                channel_id,
                message_id,
            } => self.unread.mark(channel_id, message_id),

            ServerEvent::PresenceUpdate {
                user_id,
                status,
                activities,
            } => self.present(user_id, status, activities),
            ServerEvent::UserUpdated { user } => return self.user_updated(user),
            ServerEvent::FriendRequestReceived { request }
            | ServerEvent::FriendRequestSent { request } => self.put_request(request),
            ServerEvent::FriendRequestAccepted { friend, request_id } => {
                self.requests.remove(&request_id);
                self.put_friend(friend);
            }
            ServerEvent::FriendRequestCancelled { request_id, .. }
            | ServerEvent::FriendRequestDeclined { request_id, .. } => {
                self.requests.remove(&request_id);
            }
            ServerEvent::FriendRemoved { user_id } => {
                self.friends.remove(&user_id);
            }
            ServerEvent::SpaceLayoutUpdated {
                layout,
                folders,
                updated_at,
            } => {
                let updated_at = updated_at.unwrap_or_default();
                if updated_at >= self.sidebar.updated_at {
                    self.sidebar.layout = Some(layout);
                    self.sidebar.folders = folders;
                    self.sidebar.updated_at = updated_at;
                }
            }
            ServerEvent::SidebarDmsUpdated { dm_channel_ids } => {
                self.sidebar.conversations = dm_channel_ids;
            }
            ServerEvent::NotificationSettingsUpdated { setting } => {
                return self.notification_setting_changed(setting);
            }
            event => {
                return self
                    .apply_to_spaces(event)
                    .or_else(|event| self.apply_to_conversations(*event))
                    .or_else(|event| self.apply_to_calls(*event))
                    .or_else(|event| self.apply_to_restrictions(*event))
                    .or_else(|event| self.apply_to_messages(*event))
                    .or_else(|event| self.apply_to_kept(*event))
                    .or_else(|event| self.apply_to_instance(*event))
                    // Everything else is about something that is not kept here.
                    .unwrap_or_default();
            }
        }
        Vec::new()
    }

    /// Gives the event back if it is not about a space.
    fn apply_to_spaces(&mut self, event: ServerEvent) -> Result<Vec<Need>, Box<ServerEvent>> {
        match event {
            ServerEvent::SpaceAccessChanged { space_id } => {
                if self.spaces.contains_key(&space_id) {
                    self.later.insert(space_id, Vec::new());
                    return Ok(vec![Need::Space(space_id)]);
                }
            }
            ServerEvent::SpaceUpdated { space } => {
                if let Some(known) = self.spaces.get_mut(&space.id) {
                    known.space = space;
                }
            }
            ServerEvent::JoinRequestAccepted { space, .. } => {
                return Ok(self.space_joined(*space));
            }
            ServerEvent::JoinRequestReceived { request } => {
                *self.askings.entry(request.space_id).or_default() += 1;
            }
            ServerEvent::MemberJoined { space_id, member }
            | ServerEvent::MemberUpdated { space_id, member } => {
                if let Some(space) = self.spaces.get_mut(&space_id) {
                    let user = space.add_member(member);
                    self.meet(user);
                } else if member.user_id == self.me.id && !self.later.contains_key(&space_id) {
                    // The own account came in, here or on another device.
                    self.later.insert(space_id, Vec::new());
                    return Ok(vec![Need::Space(space_id)]);
                }
            }
            ServerEvent::MemberLeft { space_id, user_id } => {
                if user_id == self.me.id {
                    self.remove_space(space_id);
                } else if let Some(space) = self.spaces.get_mut(&space_id) {
                    space.members.remove(&user_id);
                }
            }
            ServerEvent::MemberBanned { space_id, .. } => self.remove_space(space_id),
            ServerEvent::ChannelCreated { channel, space_id }
            | ServerEvent::ChannelUpdated { channel, space_id } => {
                if let Some(space) = self.spaces.get_mut(&space_id) {
                    self.homes.insert(channel.id, space_id);
                    space.put_channel(channel);
                }
            }
            ServerEvent::ChannelDeleted {
                channel_id,
                space_id,
            } => {
                if let Some(space) = self.spaces.get_mut(&space_id) {
                    space.channels.remove(&channel_id);
                    self.forget(channel_id);
                }
            }
            ServerEvent::ChannelLayoutUpdated {
                space_id,
                channels,
                categories,
            } => {
                if let Some(space) = self.spaces.get_mut(&space_id) {
                    let gone = space.arrange(channels, categories);
                    self.homes
                        .extend(space.channels.keys().map(|id| (*id, space_id)));
                    for id in gone {
                        self.forget(id);
                    }
                }
            }
            ServerEvent::CategoryCreated { category, space_id }
            | ServerEvent::CategoryUpdated { category, space_id } => {
                if let Some(space) = self.spaces.get_mut(&space_id) {
                    space.categories.insert(category.id, category);
                }
            }
            ServerEvent::CategoryDeleted {
                category_id,
                space_id,
            } => {
                if let Some(space) = self.spaces.get_mut(&space_id) {
                    space.remove_category(category_id);
                }
            }
            event => return Err(Box::new(event)),
        }
        Ok(Vec::new())
    }

    /// Gives the event back if it is not about a direct conversation.
    fn apply_to_conversations(
        &mut self,
        event: ServerEvent,
    ) -> Result<Vec<Need>, Box<ServerEvent>> {
        match event {
            ServerEvent::DmChannelCreated { dm_channel } => {
                let id = dm_channel.id;
                self.put_conversation(dm_channel);
                return Ok(counts(vec![id]));
            }
            ServerEvent::DmChannelClosed { dm_channel_id } => {
                self.conversations.remove(&dm_channel_id);
                self.forget(dm_channel_id);
            }
            ServerEvent::DmChannelUpdated {
                dm_channel_id,
                name,
                icon,
            } => {
                if let Some(conversation) = self.conversations.get_mut(&dm_channel_id) {
                    conversation.name = name;
                    conversation.icon = icon;
                }
            }
            ServerEvent::DmMemberAdded {
                dm_channel_id,
                user,
            } => {
                if let Some(conversation) = self.conversations.get_mut(&dm_channel_id)
                    && !conversation.members.contains(&user.id)
                {
                    conversation.members.push(user.id);
                }
                self.meet(user);
            }
            ServerEvent::DmMemberRemoved {
                dm_channel_id,
                user_id,
            } => {
                if let Some(conversation) = self.conversations.get_mut(&dm_channel_id) {
                    conversation.members.retain(|id| *id != user_id);
                }
            }
            ServerEvent::DmOwnerUpdated {
                dm_channel_id,
                new_owner_id,
            } => {
                if let Some(conversation) = self.conversations.get_mut(&dm_channel_id) {
                    conversation.owner_id = Some(new_owner_id);
                }
            }
            event => return Err(Box::new(event)),
        }
        Ok(Vec::new())
    }

    /// Gives the event back if it is not about who is in a call.
    fn apply_to_calls(&mut self, event: ServerEvent) -> Result<Vec<Need>, Box<ServerEvent>> {
        match event {
            ServerEvent::VoiceStateUpdate {
                channel_id,
                user_id,
                action: VoiceAction::Join,
                channel_elapsed_seconds,
            } => self
                .calls
                .join(channel_id, user_id, channel_elapsed_seconds),
            ServerEvent::VoiceStateUpdate {
                channel_id,
                user_id,
                action: VoiceAction::Leave,
                ..
            } => {
                let space = self.homes.get(&channel_id).copied();
                self.calls.leave(channel_id, user_id, space);
            }
            ServerEvent::VoiceStatusUpdate {
                user_id, status, ..
            } => self.calls.set_status(user_id, status),
            ServerEvent::SpaceVoiceState { space_id, voice } => {
                self.calls.lift_restrictions(space_id);
                self.calls.show(voice);
            }
            ServerEvent::VoiceRosterMove {
                space_id,
                user_id,
                old_channel_id,
                new_channel_id,
                channel_elapsed_seconds,
                permission_muted,
            } => {
                let whom = Restricted {
                    space_id,
                    user_id,
                    seat: None,
                };
                self.calls.r#move(
                    old_channel_id,
                    new_channel_id,
                    whom,
                    channel_elapsed_seconds,
                    permission_muted,
                );
            }
            ServerEvent::DmCallIncoming {
                dm_channel_id: conversation_id,
                caller_id,
                ..
            } => self.calls.ring(Ring {
                conversation_id,
                caller_id,
            }),
            ServerEvent::DmCallAccepted {
                dm_channel_id,
                answered_by_user_id,
            } => {
                if answered_by_user_id == self.me.id {
                    self.calls.stop_ringing(dm_channel_id);
                }
            }
            ServerEvent::DmCallRejected { dm_channel_id } => self.calls.stop_ringing(dm_channel_id),
            ServerEvent::DmCallWaiting {
                dm_channel_id,
                ends_at,
            } => self.calls.wait(dm_channel_id, ends_at),
            ServerEvent::DmCallEnded { dm_channel_id } => self.calls.forget(dm_channel_id),
            event => return Err(Box::new(event)),
        }
        Ok(Vec::new())
    }

    /// Gives the event back if it is not about what is imposed on somebody in a call.
    fn apply_to_restrictions(&mut self, event: ServerEvent) -> Result<Vec<Need>, Box<ServerEvent>> {
        let (kind, applies, space_id, user_id, seat) = match event {
            ServerEvent::VoiceSpaceMuted {
                user_id,
                channel_id,
                space_id,
                muted,
                bot_seat,
            } => {
                let seat = bot_seat.then_some(channel_id);
                (Restriction::Muted, muted, space_id, user_id, seat)
            }
            ServerEvent::VoiceSpaceDeafened {
                user_id,
                channel_id,
                space_id,
                deafened,
                bot_seat,
            } => {
                let seat = bot_seat.then_some(channel_id);
                (Restriction::Deafened, deafened, space_id, user_id, seat)
            }
            ServerEvent::VoicePermissionMuted {
                user_id,
                space_id,
                channel_id,
                muted,
            } => (
                Restriction::MayNotSpeak,
                muted,
                space_id,
                user_id,
                channel_id,
            ),
            event => return Err(Box::new(event)),
        };
        let whom = Restricted {
            space_id,
            user_id,
            seat,
        };
        self.calls.restrict(kind, whom, applies);
        Ok(Vec::new())
    }

    /// Gives the event back if it is not about messages that are there already, or about
    /// who writes one.
    fn apply_to_messages(&mut self, event: ServerEvent) -> Result<Vec<Need>, Box<ServerEvent>> {
        match event {
            ServerEvent::ReactionAdded {
                message_id,
                reaction,
            } => self
                .histories
                .change_anywhere(&Change::Reacted(message_id, Box::new(reaction))),
            ServerEvent::ReactionRemoved {
                message_id,
                user_id,
                emoji,
            } => self
                .histories
                .change_anywhere(&Change::Unreacted(message_id, user_id, emoji)),
            ServerEvent::EmbedsResolved {
                message_id,
                channel_id,
                embeds,
            }
            | ServerEvent::DmEmbedsResolved {
                message_id,
                dm_channel_id: channel_id,
                embeds,
            } => self
                .histories
                .change(channel_id, Change::Embeds(message_id, embeds)),
            ServerEvent::Typing {
                channel_id,
                user_id,
                username,
            }
            | ServerEvent::DmTyping {
                dm_channel_id: channel_id,
                user_id,
                username,
            } => {
                if user_id != self.me.id {
                    self.typing
                        .start(channel_id, user_id, username, self.now_ms);
                }
            }
            ServerEvent::DmTypingStop {
                dm_channel_id,
                user_id,
            } => self.typing.stop(dm_channel_id, user_id),
            ServerEvent::InteractionEphemeral { reply } => self.whispered(*reply),
            event => return Err(Box::new(event)),
        }
        Ok(Vec::new())
    }

    fn arrived(&mut self, message: Message) -> Vec<Need> {
        let id = message.place.channel_id;
        let is_direct = message.place.dm_channel_id.is_some();
        if is_direct && !self.conversations.contains_key(&id) {
            // A message opens a conversation again that was closed.
            return vec![Need::Conversations];
        }

        let can_be_unread =
            message.user_id != AuthorId::Account(self.me.id) && !is_passive(&message);
        if can_be_unread {
            let mentions = !is_direct && self.is_meant(&message);
            self.unread.arrived(id, message.id, mentions);
        }
        if let Some(conversation) = self.conversations.get_mut(&id) {
            conversation.last_message = preview(&message);
        }
        if let Author::Account(user) = &message.user {
            self.typing.stop(id, user.id);
            self.meet(User::clone(user));
        }
        let next = self.outbox.recognise(&message, self.me.id);
        self.histories.arrived(message.into());
        deliver(next)
    }

    /// The conversation whose list shows this message.
    fn preview_of(&mut self, id: ConversationId, message: MessageId) -> Option<&mut Conversation> {
        let conversation = self.conversations.get_mut(&id)?;
        let shown = conversation.last_message.as_ref()?.id;
        (shown == message).then_some(conversation)
    }

    /// A new text may mention the reader, or not any more.
    fn edited(&mut self, message: Message) -> Vec<Need> {
        let id = message.place.channel_id;
        if let Some(conversation) = self.preview_of(id, message.id) {
            conversation.last_message = preview(&message);
        }
        self.kept.edited(&message);
        let has_mention = message
            .content
            .as_ref()
            .is_some_and(|text| text.contains('@'));
        let may_count = has_mention || self.unread.mentions(id) > 0;
        let needs = if may_count && self.unread.awaits(id, message.id) {
            counts(vec![id])
        } else {
            Vec::new()
        };
        self.histories.change(id, Change::Edited(Box::new(message)));
        needs
    }

    fn deleted(&mut self, id: ConversationId, message: MessageId) -> Vec<Need> {
        self.kept.deleted(id, message);
        self.histories.change(id, Change::Deleted(message));
        let mut needs = Vec::new();
        if self.unread.awaits(id, message) {
            needs = counts(vec![id]);
        }
        if self.preview_of(id, message).is_some() {
            // Only the server knows what comes before it.
            needs.push(Need::Conversations);
        }
        needs
    }

    /// Whether a message mentions the reader in a way they did not suppress.
    /// Whether a message of a space mentions this person, or everybody and nobody turned that
    /// off.
    #[must_use]
    pub fn is_meant(&self, message: &Message) -> bool {
        let Some((space, _)) = self.channel(message.place.channel_id) else {
            return false;
        };
        let setting = self.notifications.get(&(space.id(), None));
        let reader = Reader {
            user_id: self.me.id,
            roles: space
                .members
                .get(&self.me.id)
                .map_or(&[], |member| member.roles.as_slice()),
            is_owner: space.space.owner_id == self.me.id,
            suppresses_everyone: setting.is_some_and(|it| it.suppress_everyone == Some(true)),
            suppresses_roles: setting.is_some_and(|it| it.suppress_roles == Some(true)),
        };

        let written = Mentions::parse(message.content.as_deref().unwrap_or_default());
        Mentions {
            users: written.users,
            // Not from the text: the server says what its author was allowed to.
            roles: message
                .mention_role_ids
                .iter()
                .flatten()
                .copied()
                .collect::<BTreeSet<RoleMention>>(),
            everyone: message.mention_everyone == Some(true),
        }
        .reach(&reader)
    }

    fn present(&mut self, id: UserId, status: Status, activities: Option<Vec<Activity>>) {
        if let Some(user) = self.people.get_mut(&id) {
            user.status = status;
        }
        if id == self.me.id {
            self.me.status = status;
        }
        match activities {
            Some(activities) if activities.is_empty() => {
                self.activities.remove(&id);
            }
            Some(activities) => {
                let known = self.activities(id);
                let activities = activities::anchored(activities, known, self.now_ms);
                self.activities.insert(id, activities);
            }
            None => {}
        }
    }

    fn user_updated(&mut self, user: User) -> Vec<Need> {
        if user.is_deleted {
            self.friends.remove(&user.id);
            self.activities.remove(&user.id);
            self.requests
                .retain(|_, request| request.from_id != user.id && request.to_id != user.id);
        }
        if user.id == self.me.id {
            if user.is_deleted {
                return vec![Need::SignOut];
            }
            let own = user.own.or(self.me.own);
            self.me = User {
                own,
                ..user.clone()
            };
        }
        self.meet(user);
        Vec::new()
    }

    fn notification_setting_changed(&mut self, setting: NotificationSetting) -> Vec<Need> {
        let space_id = setting.space_id;
        let is_whole_space = setting.channel_id.is_none();
        self.notifications
            .insert((space_id, setting.channel_id), setting);
        if !is_whole_space {
            return Vec::new();
        }
        // What counts as a mention there may be different now.
        let channels = self.spaces.get(&space_id).map(|space| &space.channels);
        let unread = channels
            .into_iter()
            .flat_map(BTreeMap::keys)
            .copied()
            .filter(|id| self.unread.is_unread(*id))
            .collect();
        counts(unread)
    }

    /// Adds a space or replaces it. Returns the channels it had before.
    fn put_space(&mut self, full: FullSpace) -> Vec<ConversationId> {
        let id = full.space.id;
        self.count_change(id);
        let people = &mut self.people;
        let space = JoinedSpace::new(full, |user| {
            people.insert(user.id, public(user));
        });
        self.homes
            .extend(space.channels.keys().map(|channel| (*channel, id)));
        let before: Vec<_> = self
            .spaces
            .insert(id, space)
            .into_iter()
            .flat_map(|before| before.channels.into_keys())
            .collect();

        for channel in &before {
            let is_gone = self
                .spaces
                .get(&id)
                .is_none_or(|space| !space.channels.contains_key(channel));
            if is_gone {
                self.forget(*channel);
            }
        }
        before
    }

    fn remove_space(&mut self, id: SpaceId) {
        self.later.remove(&id);
        self.notifications.retain(|(space, _), _| *space != id);
        self.calls.lift_restrictions(id);
        if let Some(space) = self.spaces.remove(&id) {
            for channel in space.channels.into_keys() {
                self.forget(channel);
            }
        }
    }

    fn put_conversation(&mut self, conversation: DmChannel) {
        let members = conversation.members.iter().map(|user| user.id).collect();
        for user in conversation.members {
            self.meet(user);
        }
        self.conversations.insert(
            conversation.id,
            Conversation {
                id: conversation.id,
                owner_id: conversation.owner_id,
                members,
                name: conversation.name,
                icon: conversation.icon,
                created_at: conversation.created_at,
                last_message: conversation.last_message,
            },
        );
    }

    fn put_friend(&mut self, friend: Friend) {
        self.friends.insert(friend.id, friend.added_at);
        // A friend comes with less than an account. What is known already stays.
        if let Some(user) = self.people.get_mut(&friend.id) {
            user.status = friend.status;
        } else {
            self.people.insert(friend.id, account_of(friend));
        }
    }

    fn put_request(&mut self, mut request: FriendRequest) {
        if let Some(user) = &request.user {
            self.meet(user.clone());
        }
        request.user = None;
        self.requests.insert(request.id, request);
    }

    /// Remembers who somebody is.
    fn meet(&mut self, user: User) {
        self.people.insert(user.id, public(user));
    }

    /// Forgets everything about a channel or conversation one does not see any more.
    fn forget(&mut self, id: ConversationId) {
        self.homes.remove(&id);
        self.unread.forget(id);
        self.histories.forget(id);
        self.kept.forget(id);
        self.outbox.forget(id);
        self.typing.forget(id);
        self.whispers.forget(id);
        self.calls.forget(id);
    }
}

/// An account without what only its owner is told, which is in [`World::me`].
fn public(user: User) -> User {
    User { own: None, ..user }
}

fn account_of(friend: Friend) -> User {
    User {
        id: friend.id,
        username: friend.username,
        display_name: friend.display_name,
        avatar: friend.avatar,
        banner: friend.banner,
        accent_color: friend.accent_color,
        avatar_color: friend.avatar_color,
        bio: friend.bio,
        status: friend.status,
        custom_status: friend.custom_status,
        is_admin: false,
        is_deleted: false,
        is_bot: friend.is_bot,
        discoverable: false,
        profile_updated_at: 0,
        created_at: friend.created_at,
        own: None,
    }
}

fn deliver(delivery: Option<Delivery>) -> Vec<Need> {
    delivery
        .into_iter()
        .map(|delivery| Need::Send(Box::new(delivery)))
        .collect()
}

/// A question only if there is something to ask.
fn counts(ids: Vec<ConversationId>) -> Vec<Need> {
    if ids.is_empty() {
        Vec::new()
    } else {
        vec![Need::Counts(ids)]
    }
}

/// Whether a message is only history: it is never unread and alerts nobody. These are
/// all notices of the server in channels, and in conversations the one of a pin.
fn is_passive(message: &Message) -> bool {
    if message.kind != MessageKind::System {
        return false;
    }
    let content = message.content.as_deref().unwrap_or_default();
    message.place.dm_channel_id.is_none()
        || matches!(
            serde_json::from_str(content),
            Ok(SystemEvent::MessagePinned { .. })
        )
}

/// The line under the name of a conversation.
fn preview(message: &Message) -> Option<DmPreview> {
    let AuthorId::Account(user_id) = message.user_id else {
        return None;
    };
    Some(DmPreview {
        id: message.id,
        dm_channel_id: message.place.channel_id,
        user_id,
        content: message.content.clone(),
        created_at: message.created_at,
        kind: message.kind,
        attachments: message
            .attachments
            .iter()
            .map(|file| PreviewAttachment {
                mimetype: file.mimetype.clone(),
                filename: file.original_name.clone(),
            })
            .collect(),
    })
}

/// The space an event changes, if it has to be made again on one that was loaded.
const fn changed_space(event: &ServerEvent) -> Option<SpaceId> {
    match event {
        ServerEvent::SpaceUpdated { space } => Some(space.id),
        ServerEvent::MemberJoined { space_id, .. }
        | ServerEvent::MemberUpdated { space_id, .. }
        | ServerEvent::MemberLeft { space_id, .. }
        | ServerEvent::ChannelCreated { space_id, .. }
        | ServerEvent::ChannelUpdated { space_id, .. }
        | ServerEvent::ChannelDeleted { space_id, .. }
        | ServerEvent::ChannelLayoutUpdated { space_id, .. }
        | ServerEvent::CategoryCreated { space_id, .. }
        | ServerEvent::CategoryUpdated { space_id, .. }
        | ServerEvent::CategoryDeleted { space_id, .. } => Some(*space_id),
        _ => None,
    }
}
