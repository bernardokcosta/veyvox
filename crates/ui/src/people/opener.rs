use dioxus::prelude::*;
use veyvox_client::world::spaces::JoinedSpace;
use veyvox_domain::ids::{ConversationId, SpaceId, UserId};

use super::{People, use_people};
use crate::{
    layers::{Handle, Side},
    talk::space_of,
};

fn space_around(people: &People, place: ConversationId) -> Option<SpaceId> {
    let known = people.desk.known.peek();
    known
        .as_ref()
        .and_then(|world| space_of(world, place))
        .map(JoinedSpace::id)
}

/// Shows the small profile of somebody with a click on what is in it. Only shows what is in it
/// without anybody.
#[component]
pub(crate) fn Opener(
    #[props(!optional)] user: Option<UserId>,
    /// Where they are named.
    place: ConversationId,
    class: String,
    #[props(default)] style: String,
    /// For the other button. Without it that is about what is around this.
    onmenu: Option<EventHandler<MouseEvent>>,
    children: Element,
) -> Element {
    let people = use_people();
    let mut element = use_signal(|| None::<Handle>);
    let Some(user) = user else {
        return rsx! {
            span { class, style, dir: "auto", {children} }
        };
    };
    rsx! {
        span {
            class: "cursor-pointer {class}",
            style,
            // Names have a direction of their own.
            dir: "auto",
            onmounted: move |event| element.set(Some(Handle(event.data()))),
            onclick: move |event| {
                event.stop_propagation();
                let space = space_around(&people, place);
                people.show_next_to(user, space, element.peek().clone(), Side::Right);
            },
            oncontextmenu: move |event| {
                if let Some(onmenu) = onmenu {
                    onmenu.call(event);
                }
            },
            {children}
        }
    }
}
