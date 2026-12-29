//! Windows about people and conversations.

mod add_to_conversation;
mod bookmarks;
mod group_form;
mod group_settings;
mod invite_friend;
mod new_conversation;
mod profile;

pub(super) use self::{
    add_to_conversation::AddToConversation, bookmarks::Bookmarks, group_settings::GroupSettings,
    invite_friend::InviteFriend, new_conversation::NewConversation, profile::Profile,
};

pub(crate) use self::{
    bookmarks::BookmarkList,
    group_form::{Group, GroupPicture, NAME_MAX, use_group_form, use_saving},
};

/// The server lets no more into a group.
pub(crate) const MOST_MEMBERS: usize = 10;

/// The pages of the settings of a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum GroupTab {
    #[default]
    Overview,
    Members,
}
