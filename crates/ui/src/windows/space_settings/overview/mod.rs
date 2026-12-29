//! What a space is called and how it looks, who can enter it, where those go who are away,
//! and what its owner can do.

mod access;
mod away;
mod identity;
mod owner;
mod requests;

use dioxus::prelude::*;
use veyvox_domain::{ids::SpaceId, permissions::Permissions};

use super::change::use_change;
use crate::account::use_view;

#[component]
pub(super) fn Overview(space: SpaceId) -> Element {
    let rights = use_view(move |world| {
        let known = world.space(space)?;
        let is_owner = known.space.owner_id == world.me().id;
        let can_manage = known.my_permissions.contains(Permissions::MANAGE_SPACE);
        Some((is_owner, can_manage))
    });
    let Some((is_owner, can_manage)) = rights.flatten() else {
        return rsx! {};
    };
    rsx! {
        div { class: "space-y-8",
            identity::Identity { space, can_manage }
            if can_manage {
                access::Access { space }
                away::Away { space }
            }
            if is_owner {
                owner::Danger { space }
            }
        }
    }
}
