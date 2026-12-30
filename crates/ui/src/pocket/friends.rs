use dioxus::prelude::*;

use crate::frame::friends::FriendsPage;

#[component]
pub(super) fn FriendsScreen() -> Element {
    rsx! {
        FriendsPage {}
    }
}
