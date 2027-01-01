//! What games ask for.

use std::collections::BTreeSet;

use dioxus::prelude::*;
use veyvox_protocol::games::Permission;

use crate::texts::use_texts;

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
