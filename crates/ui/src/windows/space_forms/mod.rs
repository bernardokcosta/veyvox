//! Forms for what is made and changed in a space.

mod category_settings;
mod channel_settings;
mod create_category;
mod create_channel;
mod create_space;
mod enter;
mod entry;
mod invitation;
mod invite;
mod join_space;
mod overview;
mod pages;
mod topic;
mod transfer_space;
pub(super) mod visibility;
mod voice_quality;
mod webhooks;

use self::topic::{TOPIC_MOST, normal_topic};

pub(super) use self::{
    category_settings::CategorySettings, channel_settings::ChannelSettings,
    create_category::CreateCategory, create_channel::CreateChannel, create_space::CreateSpace,
    invitation::Invitation, invite::Invite, join_space::JoinSpace, transfer_space::TransferSpace,
};
pub(crate) use self::{
    invitation::{Invalid, Loading, Preview},
    join_space::wrong as wrong_invite,
};

/// How long the name of a channel or a category can be.
const NAME_MOST: usize = 100;
