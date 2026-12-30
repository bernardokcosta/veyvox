use dioxus::prelude::*;
use veyvox_domain::permissions::Permissions;

use super::Check;
use crate::texts::use_texts;

/// A permission and the key of its name.
type Named = (Permissions, &'static str);

/// All permissions, in the groups and the order in which every form shows them.
const GROUPS: [(&str, &[Named]); 3] = [
    (
        "spaces:roles.groups.general",
        &[
            (Permissions::ADMINISTRATOR, "administrator"),
            (Permissions::VIEW_CHANNEL, "viewChannel"),
            (Permissions::MANAGE_CHANNELS, "manageChannels"),
            (Permissions::MANAGE_ROLES, "manageRoles"),
            (Permissions::MANAGE_SPACE, "manageSpace"),
            (Permissions::CREATE_STICKERS, "createStickers"),
            (Permissions::MANAGE_STICKERS, "manageStickers"),
            (Permissions::CREATE_INVITE, "createInvite"),
            (Permissions::KICK_MEMBERS, "kickMembers"),
            (Permissions::BAN_MEMBERS, "banMembers"),
        ],
    ),
    (
        "spaces:roles.groups.text",
        &[
            (Permissions::SEND_MESSAGES, "sendMessages"),
            (Permissions::MANAGE_MESSAGES, "manageMessages"),
            (Permissions::MANAGE_WEBHOOKS, "manageWebhooks"),
            (Permissions::ATTACH_FILES, "attachFiles"),
            (Permissions::MENTION_EVERYONE, "mentionEveryone"),
            (Permissions::READ_MESSAGE_HISTORY, "readMessageHistory"),
            (Permissions::ADD_REACTIONS, "addReactions"),
        ],
    ),
    (
        "spaces:roles.groups.voice",
        &[
            (Permissions::CONNECT, "connect"),
            (Permissions::SPEAK, "speak"),
            (Permissions::MUTE_MEMBERS, "muteMembers"),
            (Permissions::DEAFEN_MEMBERS, "deafenMembers"),
            (Permissions::MOVE_MEMBERS, "moveMembers"),
            (Permissions::DISCONNECT_MEMBERS, "disconnectMembers"),
            (Permissions::STREAM, "stream"),
        ],
    ),
];

/// Permissions to tick, in groups.
#[component]
pub(crate) fn PermissionList(
    /// Those that can be chosen. The others are not there.
    #[props(default = Permissions::all())]
    offered: Permissions,
    /// Those that are.
    value: Permissions,
    /// Those that are there and cannot be changed.
    #[props(default = Permissions::empty())]
    locked: Permissions,
    #[props(default)] is_off_limits: bool,
    onchange: Callback<Permissions>,
) -> Element {
    let texts = use_texts();
    let groups = GROUPS.map(|(title, named)| {
        let offered: Vec<Named> = named
            .iter()
            .copied()
            .filter(|(permission, _)| offered.contains(*permission))
            .collect();
        (title, offered)
    });
    rsx! {
        div { class: "space-y-3",
            for (title , named) in groups.into_iter().filter(|(_, named)| !named.is_empty()) {
                div { key: "{title}", role: "group", class: "min-w-0",
                    div { class: "text-[11px] font-semibold text-txt-tertiary uppercase tracking-wider mb-1.5",
                        {texts.get(title)}
                    }
                    div { class: "space-y-1",
                        for (permission , name) in named {
                            Line {
                                key: "{name}",
                                name: texts.get(&format!("spaces:permissions.names.{name}")),
                                is_on: value.contains(permission),
                                is_off_limits: is_off_limits || locked.contains(permission),
                                onchange: move |is_on| {
                                    let mut value = value;
                                    value.set(permission, is_on);
                                    onchange.call(value);
                                },
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn Line(name: String, is_on: bool, is_off_limits: bool, onchange: Callback<bool>) -> Element {
    rsx! {
        div {
            class: "flex items-center gap-2 text-sm",
            class: if is_off_limits { "opacity-50 cursor-default" } else { "cursor-pointer" },
            onclick: move |_| {
                if !is_off_limits {
                    onchange.call(!is_on);
                }
            },
            Check { is_on, is_off_limits, name: name.clone(), size: 14, onchange }
            span { class: "text-txt-primary", {name} }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_permission_can_be_chosen_once() {
        let named = GROUPS.iter().flat_map(|(_, named)| named.iter());
        let mut seen = Permissions::empty();
        for (permission, name) in named {
            assert!(!seen.intersects(*permission), "{name} is there twice");
            seen |= *permission;
        }
        assert_eq!(seen, Permissions::all());
    }
}
