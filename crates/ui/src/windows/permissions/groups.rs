//! Which permissions are shown where, and what they are called.

use veyvox_domain::permissions::Permissions;

/// Some permissions, in the order in which they are shown.
pub(crate) type Bits = &'static [Permissions];

/// Those of a role, under the key of their name.
pub(super) const ROLE_GROUPS: [(&str, Bits); 3] = [
    (
        "spaces:roles.groups.general",
        &[
            Permissions::ADMINISTRATOR,
            Permissions::VIEW_CHANNEL,
            Permissions::MANAGE_CHANNELS,
            Permissions::MANAGE_ROLES,
            Permissions::MANAGE_SPACE,
            Permissions::CREATE_STICKERS,
            Permissions::MANAGE_STICKERS,
            Permissions::CREATE_INVITE,
            Permissions::KICK_MEMBERS,
            Permissions::BAN_MEMBERS,
        ],
    ),
    (
        "spaces:roles.groups.text",
        &[
            Permissions::SEND_MESSAGES,
            Permissions::MANAGE_MESSAGES,
            Permissions::MANAGE_WEBHOOKS,
            Permissions::ATTACH_FILES,
            Permissions::MENTION_EVERYONE,
            Permissions::READ_MESSAGE_HISTORY,
            Permissions::ADD_REACTIONS,
        ],
    ),
    (
        "spaces:roles.groups.voice",
        &[
            Permissions::CONNECT,
            Permissions::SPEAK,
            Permissions::MUTE_MEMBERS,
            Permissions::DEAFEN_MEMBERS,
            Permissions::MOVE_MEMBERS,
            Permissions::DISCONNECT_MEMBERS,
            Permissions::STREAM,
        ],
    ),
];

/// What a text channel can change.
pub(crate) const TEXT_CHANNEL: Bits = &[
    Permissions::VIEW_CHANNEL,
    Permissions::SEND_MESSAGES,
    Permissions::MANAGE_MESSAGES,
    Permissions::MANAGE_WEBHOOKS,
    Permissions::ATTACH_FILES,
    Permissions::MENTION_EVERYONE,
    Permissions::READ_MESSAGE_HISTORY,
    Permissions::ADD_REACTIONS,
];

/// What a voice channel can change.
pub(crate) const VOICE_CHANNEL: Bits = &[
    Permissions::VIEW_CHANNEL,
    Permissions::CONNECT,
    Permissions::SPEAK,
    Permissions::STREAM,
    Permissions::MUTE_MEMBERS,
    Permissions::DEAFEN_MEMBERS,
    Permissions::MOVE_MEMBERS,
    Permissions::DISCONNECT_MEMBERS,
];

/// What a category can change: anything a channel in it can.
pub(crate) const CATEGORY: Bits = &[
    Permissions::VIEW_CHANNEL,
    Permissions::SEND_MESSAGES,
    Permissions::MANAGE_MESSAGES,
    Permissions::MANAGE_WEBHOOKS,
    Permissions::ATTACH_FILES,
    Permissions::MENTION_EVERYONE,
    Permissions::READ_MESSAGE_HISTORY,
    Permissions::ADD_REACTIONS,
    Permissions::CONNECT,
    Permissions::SPEAK,
    Permissions::STREAM,
    Permissions::MUTE_MEMBERS,
    Permissions::DEAFEN_MEMBERS,
    Permissions::MOVE_MEMBERS,
    Permissions::DISCONNECT_MEMBERS,
];

/// Under which key the name of a permission is.
pub(crate) fn name(bit: Permissions) -> &'static str {
    const NAMES: [(Permissions, &str); 24] = [
        (
            Permissions::ADMINISTRATOR,
            "spaces:permissions.names.administrator",
        ),
        (
            Permissions::VIEW_CHANNEL,
            "spaces:permissions.names.viewChannel",
        ),
        (
            Permissions::MANAGE_CHANNELS,
            "spaces:permissions.names.manageChannels",
        ),
        (
            Permissions::MANAGE_ROLES,
            "spaces:permissions.names.manageRoles",
        ),
        (
            Permissions::MANAGE_SPACE,
            "spaces:permissions.names.manageSpace",
        ),
        (
            Permissions::CREATE_STICKERS,
            "spaces:permissions.names.createStickers",
        ),
        (
            Permissions::MANAGE_STICKERS,
            "spaces:permissions.names.manageStickers",
        ),
        (
            Permissions::CREATE_INVITE,
            "spaces:permissions.names.createInvite",
        ),
        (
            Permissions::KICK_MEMBERS,
            "spaces:permissions.names.kickMembers",
        ),
        (
            Permissions::BAN_MEMBERS,
            "spaces:permissions.names.banMembers",
        ),
        (
            Permissions::SEND_MESSAGES,
            "spaces:permissions.names.sendMessages",
        ),
        (
            Permissions::MANAGE_MESSAGES,
            "spaces:permissions.names.manageMessages",
        ),
        (
            Permissions::ATTACH_FILES,
            "spaces:permissions.names.attachFiles",
        ),
        (
            Permissions::READ_MESSAGE_HISTORY,
            "spaces:permissions.names.readMessageHistory",
        ),
        (
            Permissions::ADD_REACTIONS,
            "spaces:permissions.names.addReactions",
        ),
        (Permissions::CONNECT, "spaces:permissions.names.connect"),
        (Permissions::SPEAK, "spaces:permissions.names.speak"),
        (
            Permissions::MUTE_MEMBERS,
            "spaces:permissions.names.muteMembers",
        ),
        (
            Permissions::DEAFEN_MEMBERS,
            "spaces:permissions.names.deafenMembers",
        ),
        (
            Permissions::MOVE_MEMBERS,
            "spaces:permissions.names.moveMembers",
        ),
        (Permissions::STREAM, "spaces:permissions.names.stream"),
        (
            Permissions::DISCONNECT_MEMBERS,
            "spaces:permissions.names.disconnectMembers",
        ),
        (
            Permissions::MENTION_EVERYONE,
            "spaces:permissions.names.mentionEveryone",
        ),
        (
            Permissions::MANAGE_WEBHOOKS,
            "spaces:permissions.names.manageWebhooks",
        ),
    ];
    NAMES
        .iter()
        .find(|(known, _)| *known == bit)
        .map_or_default(|(_, name)| *name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_permission_has_a_name_and_is_in_one_group_of_a_role() {
        let grouped: Vec<_> = ROLE_GROUPS.iter().flat_map(|(_, bits)| *bits).collect();
        for bit in Permissions::all().iter() {
            assert!(!name(bit).is_empty(), "{bit}");
            assert_eq!(grouped.iter().filter(|it| ***it == bit).count(), 1, "{bit}");
        }
    }

    #[test]
    fn a_category_can_change_what_its_channels_can() {
        for bit in TEXT_CHANNEL.iter().chain(VOICE_CHANNEL) {
            assert!(CATEGORY.contains(bit), "{bit}");
        }
    }
}
