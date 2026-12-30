//! What covers the whole page: settings, and the forms for what somebody makes. One at a
//! time; questions and pickers open above it by themselves.

mod frame;
mod member_roles;
mod notifications;
mod people;
mod permissions;
pub(crate) mod picture;
mod settings;
mod share_screen;
mod share_sheet;
mod space_forms;
mod space_parts;
mod space_settings;

use dioxus::prelude::*;
use veyvox_domain::ids::{CategoryId, ConversationId, SpaceId, UserId};

pub(crate) use self::{
    frame::{LargeWindow, PinArea, Pinned, SettingsFrame, Tab, Tabs, use_is_covered},
    notifications::NotificationControls,
    people::{
        BookmarkList, Group, GroupPicture, GroupTab, MOST_MEMBERS, NAME_MAX, use_group_form,
        use_saving,
    },
    settings::{
        SettingsPage, SettingsTab,
        instance::{Part as InstancePart, Section as InstanceSection},
        use_standing,
    },
    space_forms::{Invalid, Loading, Preview, wrong_invite},
    space_settings::SpaceTab,
};

use crate::{games::Games, soundboard::SoundboardWindow, talk::SendTo};

/// What can be open.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Window {
    /// Those of the account, this device, and for admins the server.
    Settings(SettingsTab),
    SpaceSettings(SpaceId, SpaceTab),
    CreateSpace,
    JoinSpace,
    /// What an invite with this code leads to.
    Invitation(String),
    /// The same as a page of its own, for somebody whose browser opened it.
    Invited(String),
    /// Lets people into a space.
    Invite(SpaceId),
    CreateChannel(SpaceId, Option<CategoryId>),
    CreateCategory(SpaceId),
    ChannelSettings(SpaceId, ConversationId),
    CategorySettings(SpaceId, CategoryId),
    MemberRoles(SpaceId, UserId),
    /// What to be told about, in a space or one of its channels.
    Notifications(SpaceId, Option<ConversationId>),
    /// Makes somebody else the owner.
    TransferSpace(SpaceId),
    /// The whole profile of somebody, as in this space if there is one.
    Profile(UserId, Option<SpaceId>),
    /// Invites a friend into a space.
    InviteFriend(UserId),
    NewConversation,
    /// Chooses where something goes that another app handed over.
    SendTo,
    GroupSettings(ConversationId, GroupTab),
    /// Makes a group larger, or one out of a conversation.
    AddToConversation(ConversationId),
    Bookmarks,
    /// Chooses which screen the call sees, and how.
    ShareScreen,
    /// The sounds of the call's space.
    Soundboard,
    /// Chooses a game for the call in a voice channel.
    Games(ConversationId),
    /// A picture as large as it fits.
    Picture(picture::Subject),
}

/// Opens and closes windows.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Windows(Signal<Option<Window>>);

impl Windows {
    pub(crate) fn new() -> Self {
        Self(Signal::new(None))
    }

    /// Opens it instead of the one that is open.
    pub(crate) fn open(mut self, window: Window) {
        self.0.set(Some(window));
    }

    pub(crate) fn is_open(self, window: &Window) -> bool {
        self.0.read().as_ref() == Some(window)
    }

    /// The one that is open.
    pub(crate) fn shown(self) -> Option<Window> {
        self.0.read().clone()
    }

    pub(crate) fn close(mut self) {
        self.0.set(None);
    }

    /// Closes the picture that this component opened.
    pub(crate) fn close_picture_of(self, owner: ScopeId) {
        let is_open = matches!(
            &*self.0.peek(),
            Some(Window::Picture(subject)) if subject.owner == owner
        );
        if is_open {
            self.close();
        }
    }
}

pub(crate) fn use_windows() -> Windows {
    use_context()
}

/// Where the open window is. Once, for whoever is signed in.
#[component]
pub(crate) fn WindowLayer() -> Element {
    let windows = use_windows();
    let shown = windows.0.read().clone();
    let Some(window) = shown else {
        return rsx! {};
    };
    match window {
        Window::Settings(tab) => rsx! {
            settings::Settings { first: tab }
        },
        Window::SpaceSettings(space, tab) => rsx! {
            space_settings::SpaceSettings { space, first: tab }
        },
        Window::CreateSpace => rsx! {
            space_forms::CreateSpace {}
        },
        Window::JoinSpace => rsx! {
            space_forms::JoinSpace {}
        },
        Window::Invitation(code) => rsx! {
            for code in [code] {
                space_forms::Invitation { key: "{code}", code }
            }
        },
        Window::Invited(code) => rsx! {
            for code in [code] {
                space_forms::Invitation { key: "{code}", code, is_page: true }
            }
        },
        Window::Invite(space) => rsx! {
            space_forms::Invite { space }
        },
        Window::CreateChannel(space, category) => rsx! {
            space_forms::CreateChannel { space, category }
        },
        Window::CreateCategory(space) => rsx! {
            space_forms::CreateCategory { space }
        },
        Window::ChannelSettings(space, channel) => rsx! {
            space_forms::ChannelSettings { space, channel }
        },
        Window::CategorySettings(space, category) => rsx! {
            space_forms::CategorySettings { space, category }
        },
        Window::MemberRoles(space, user) => rsx! {
            member_roles::MemberRoles { space, user }
        },
        Window::Notifications(space, channel) => rsx! {
            notifications::Notifications { space, channel }
        },
        Window::TransferSpace(space) => rsx! {
            space_forms::TransferSpace { space }
        },
        Window::Profile(user, space) => rsx! {
            people::Profile { user, space }
        },
        Window::InviteFriend(user) => rsx! {
            people::InviteFriend { user }
        },
        Window::NewConversation => rsx! {
            people::NewConversation {}
        },
        Window::SendTo => rsx! {
            SendTo {}
        },
        Window::GroupSettings(id, tab) => rsx! {
            people::GroupSettings { id, first: tab }
        },
        Window::AddToConversation(id) => rsx! {
            people::AddToConversation { id }
        },
        Window::ShareScreen => rsx! {
            share_screen::ShareScreen { onclose: move |()| windows.close() }
        },
        Window::Soundboard => rsx! {
            SoundboardWindow { onclose: move |()| windows.close() }
        },
        Window::Bookmarks => rsx! {
            people::Bookmarks {}
        },
        Window::Games(channel) => rsx! {
            Games { channel }
        },
        Window::Picture(subject) => rsx! {
            picture::Picture { subject }
        },
    }
}
