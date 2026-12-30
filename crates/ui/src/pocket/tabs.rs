use dioxus::prelude::*;
use veyvox_client::world::World;

use super::{shapes, trail::Root, use_pocket};
use crate::{account::use_view, parts::Drawn, texts::use_texts, updates::use_updates};

const SPACES: &str = "M3.75 6A2.25 2.25 0 016 3.75h2.25A2.25 2.25 0 0110.5 6v2.25a2.25 2.25 0 01-2.25 2.25H6a2.25 2.25 0 01-2.25-2.25V6zM3.75 15.75A2.25 2.25 0 016 13.5h2.25a2.25 2.25 0 012.25 2.25V18a2.25 2.25 0 01-2.25 2.25H6A2.25 2.25 0 013.75 18v-2.25zM13.5 6a2.25 2.25 0 012.25-2.25H18A2.25 2.25 0 0120.25 6v2.25A2.25 2.25 0 0118 10.5h-2.25a2.25 2.25 0 01-2.25-2.25V6zM13.5 15.75a2.25 2.25 0 012.25-2.25H18a2.25 2.25 0 012.25 2.25V18A2.25 2.25 0 0118 20.25h-2.25A2.25 2.25 0 0113.5 18v-2.25z";
const YOU: &str = "M15.75 6a3.75 3.75 0 11-7.5 0 3.75 3.75 0 017.5 0zM4.501 20.118a7.5 7.5 0 0114.998 0A17.933 17.933 0 0112 21.75c-2.676 0-5.216-.584-7.499-1.632z";

/// What waits behind a tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Waiting {
    Nothing,
    Something,
    Count(usize),
}

fn waiting(world: &World, root: Root) -> Waiting {
    let some = |is_so: bool| {
        if is_so {
            Waiting::Something
        } else {
            Waiting::Nothing
        }
    };
    match root {
        Root::Spaces => some(world.spaces().any(|space| world.is_space_unread(space))),
        Root::Conversations => {
            let all = world.conversations(None).into_iter();
            match all.filter(|it| world.unread().is_unread(it.id)).count() {
                0 => Waiting::Nothing,
                count => Waiting::Count(count),
            }
        }
        Root::You => some(world.askers().next().is_some()),
    }
}

/// The first screens, at the bottom of them.
#[component]
pub(super) fn RootTabs() -> Element {
    rsx! {
        nav {
            class: "glass-bubble flex items-center justify-around flex-shrink-0",
            style: "padding-bottom:var(--safe-bottom);height:calc(56px + var(--safe-bottom))",
            RootTab { root: Root::Spaces, shape: SPACES, name: "mobile:nav.spaces" }
            RootTab {
                root: Root::Conversations,
                shape: shapes::CONVERSATIONS,
                name: "mobile:nav.dms",
            }
            RootTab { root: Root::You, shape: YOU, name: "mobile:nav.you" }
        }
    }
}

#[component]
fn RootTab(root: Root, shape: &'static str, name: &'static str) -> Element {
    let texts = use_texts();
    let pocket = use_pocket();
    let updates = use_updates();
    let is_open = pocket.trail.read().root() == root;
    let waiting = use_view(move |world| waiting(world, root)).unwrap_or(Waiting::Nothing);
    let waiting = if root == Root::You && updates.has_news() {
        Waiting::Something
    } else {
        waiting
    };
    rsx! {
        button {
            r#type: "button",
            class: "flex flex-col items-center justify-center gap-0.5 flex-1 py-2 touch:min-h-10 relative transition-colors",
            class: if is_open { "text-accent-primary" } else { "text-txt-secondary" },
            "aria-current": if is_open { "page" },
            onclick: move |_| pocket.show(root),
            div { class: "relative",
                Drawn { shape, line: 1.5 }
                match waiting {
                    Waiting::Nothing => rsx! {},
                    Waiting::Something => rsx! {
                        span { class: "absolute -top-0.5 -right-0.5 w-2.5 h-2.5 bg-notification rounded-full" }
                    },
                    Waiting::Count(count) => rsx! {
                        span { class: "absolute -top-1 -right-2 min-w-[16px] h-4 px-1 bg-notification text-white text-[10px] font-bold rounded-full flex items-center justify-center",
                            {if count > 99 { "99+".to_owned() } else { count.to_string() }}
                        }
                    },
                }
            }
            span { class: "text-[10px] font-medium", {texts.get(name)} }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use veyvox_client::world::fixtures::{hear, world};

    use super::*;

    #[test]
    fn nothing_waits_where_everything_is_read() {
        let mut world = world();
        assert_eq!(waiting(&world, Root::Spaces), Waiting::Something);

        for id in world.unread_conversations() {
            let all = json!({ "type": "channel_ack", "channelId": id, "messageId": "999999" });
            hear(&mut world, all);
        }

        assert_eq!(waiting(&world, Root::Spaces), Waiting::Nothing);
        assert_eq!(waiting(&world, Root::Conversations), Waiting::Nothing);
    }
}
