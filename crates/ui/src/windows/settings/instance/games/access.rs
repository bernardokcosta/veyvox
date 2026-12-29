//! What games ask for.

use std::collections::BTreeSet;

use dioxus::prelude::*;
use veyvox_protocol::games::Permission;

use crate::{parts::Toggle, texts::use_texts};

const fn meaning(permission: Permission) -> &'static str {
    match permission {
        Permission::VoicePresence => "admin:games.permissions.voicePresence",
        Permission::ProfilesRead => "admin:games.permissions.profilesRead",
        Permission::RankingRead => "admin:games.permissions.rankingRead",
        Permission::RankingWrite => "admin:games.permissions.rankingWrite",
        Permission::RealtimeData => "admin:games.permissions.realtimeData",
    }
}

#[component]
pub(super) fn Permissions(permissions: BTreeSet<Permission>) -> Element {
    let texts = use_texts();
    rsx! {
        ul { class: "list-disc ps-5 space-y-0.5",
            for permission in permissions {
                li { key: "{permission:?}", {texts.get(meaning(permission))} }
            }
        }
    }
}

/// Whether players may be connected to each other, and what that means for them.
#[component]
pub(super) fn DirectSwitch(
    /// The game.
    name: String,
    is_allowed: bool,
    /// Whether the game asks for it and nobody answered.
    #[props(default)]
    is_undecided: bool,
    is_off_limits: bool,
    onchange: Callback<bool>,
) -> Element {
    let texts = use_texts();
    rsx! {
        div { class: "flex items-center justify-between gap-3",
            div { class: "min-w-0",
                div { class: "text-xs text-txt-secondary", {texts.get("admin:games.direct.label")} }
                div { class: "text-[11px] text-txt-tertiary mt-0.5", {texts.get("admin:games.direct.hint")} }
                if is_undecided {
                    div { class: "text-[11px] text-accent-amber mt-0.5", {texts.get("admin:games.direct.undecided")} }
                }
            }
            Toggle {
                is_on: is_allowed,
                is_off_limits,
                name: texts.fill("admin:games.direct.aria", &[("name", &name)]),
                onchange,
            }
        }
    }
}
