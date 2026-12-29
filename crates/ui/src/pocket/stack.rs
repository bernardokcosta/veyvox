//! The screens above one another. A new one comes in from the right and goes out there.

use std::time::Duration;

use dioxus::prelude::*;
use veyvox_client::time::sleep;

use super::{
    bookmarks::BookmarksScreen,
    conversations::ConversationsScreen,
    friends::FriendsScreen,
    group::GroupScreen,
    instance::InstanceScreen,
    members::MembersScreen,
    room::RoomScreen,
    settings::{SettingScreen, SettingsScreen},
    spaces::SpacesScreen,
    talk::TalkScreen,
    trail::{Root, Step, Stop},
    use_pocket,
    you::YouScreen,
};

/// How long one takes to come or to go.
const MOVING: Duration = Duration::from_millis(200);

#[component]
pub(super) fn Stack() -> Element {
    let pocket = use_pocket();
    let mut drawn = use_signal(|| pocket.trail.peek().stops().to_vec());
    // It is closed already, and still seen for a moment.
    let mut leaving = use_signal(|| None::<Stop>);
    let mut turn = use_signal(|| 0_u32);
    let mut is_moving = use_signal(|| false);
    use_effect(move || {
        let now = pocket.trail.read().stops().to_vec();
        let before = drawn.peek().clone();
        if before == now {
            return;
        }
        let gone = before.last().copied();
        leaving.set(gone.filter(|last| !now.iter().any(|stop| stop.id == last.id)));
        drawn.set(now);
        is_moving.set(true);
        let own = *turn.peek() + 1;
        turn.set(own);
        spawn(async move {
            sleep(MOVING).await;
            if *turn.peek() == own {
                leaving.set(None);
                is_moving.set(false);
            }
        });
    });

    let top = drawn.read().last().map(|stop| stop.id);
    let is_moving = is_moving();
    let hidden = |is_top: bool| {
        if is_top || is_moving {
            ""
        } else {
            "visibility:hidden;"
        }
    };
    rsx! {
        div { class: "relative flex-1 overflow-hidden",
            div { class: "flex flex-col h-full", style: hidden(top.is_none()),
                match pocket.trail.read().root() {
                    Root::Spaces => rsx! {
                        SpacesScreen {}
                    },
                    Root::Conversations => rsx! {
                        ConversationsScreen {}
                    },
                    Root::You => rsx! {
                        YouScreen {}
                    },
                }
            }
            for stop in drawn.read().iter().copied().chain(leaving()) {
                div {
                    key: "{stop.id}",
                    class: "absolute inset-0 bg-surface-base z-10 flex flex-col overflow-hidden",
                    class: if leaving().is_some_and(|gone| gone.id == stop.id) { "transition-transform duration-200 ease-out translate-x-full" } else { "animate-slide-in-right" },
                    style: hidden(top == Some(stop.id)),
                    Screen { step: stop.step }
                }
            }
        }
    }
}

#[component]
fn Screen(step: Step) -> Element {
    match step {
        Step::Talk(place) => rsx! {
            TalkScreen { place }
        },
        Step::Friends => rsx! {
            FriendsScreen {}
        },
        Step::Bookmarks => rsx! {
            BookmarksScreen {}
        },
        Step::Settings => rsx! {
            SettingsScreen {}
        },
        Step::Setting(tab) => rsx! {
            SettingScreen { tab }
        },
        Step::Instance(section) => rsx! {
            InstanceScreen { section }
        },
        Step::Members(space) => rsx! {
            MembersScreen { space }
        },
        Step::Group(id) => rsx! {
            GroupScreen { id }
        },
        Step::Call => rsx! {
            RoomScreen {}
        },
    }
}
