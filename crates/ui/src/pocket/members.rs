use dioxus::prelude::*;
use veyvox_domain::ids::SpaceId;

use super::Header;
use crate::{
    frame::right::members::{MemberList, use_count},
    texts::use_texts,
};

/// Everybody in a space who can see the channel below this.
#[component]
pub(super) fn MembersScreen(space: SpaceId) -> Element {
    let texts = use_texts();
    let title = match use_count(space) {
        Some(count) if count > 0 => texts.count("spaces:members.titleWithCount", count as u64),
        _ => texts.get("common:labels.members"),
    };
    rsx! {
        Header { title }
        div { class: "flex-1 min-h-0 overflow-y-auto", MemberList { id: space } }
    }
}
