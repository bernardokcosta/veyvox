//! The bar on top of a window that the app draws itself: where somebody is, and the buttons of
//! the window. Browsers and phones have none. See `docs/systems/desktop.md`.

use std::rc::Rc;

use dioxus::{html::input_data::MouseButton, prelude::*};
use veyvox_client::world::{Conversation, World};
use veyvox_domain::ids::SpaceId;

use crate::{
    account::use_view,
    host::{Host, now_ms, use_host},
    parts::{Avatar, Family, Icon, shapes},
    place::{Place, use_place},
    system::{TitleBar, WindowOrder, WindowShape},
    texts::use_texts,
    watched::use_watched,
    wording::conversation_name,
};

/// How high it is.
const HEIGHT: u16 = 32;
/// Two presses within so many milliseconds are one double click.
const DOUBLE_CLICK: i64 = 400;

const PERSON: &str = "M12 12c2.21 0 4-1.79 4-4s-1.79-4-4-4-4 1.79-4 4 1.79 4 4 4zm0 2c-2.67 0-8 1.34-8 4v2h16v-2c0-2.66-5.33-4-8-4z";
const MINIMIZE: &str = "M4 11.25h16v1.5H4z";
const MAXIMIZE: &str = "M4 4h16v16H4zM5.5 5.5v13h13v-13z";
const RESTORE: &str = "M8 4h12v12h-4v4H4V8h4zM9.5 5.5V8H16v6.5h2.5v-9zM5.5 9.5v9h9v-9z";
const CLOSE: &str =
    "M5.1 4L12 10.9 18.9 4 20 5.1 13.1 12 20 18.9 18.9 20 12 13.1 5.1 20 4 18.9 10.9 12 4 5.1z";

/// What the bar says.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Caption {
    name: String,
    sign: Sign,
}

/// The small picture before it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Sign {
    Person,
    Group,
    Space {
        id: SpaceId,
        picture: Option<String>,
        color: Option<String>,
    },
}

/// What whoever is signed in tells the bar, which is around everything.
#[derive(Clone, Copy)]
struct Captioned(Signal<Option<Caption>>);

/// Says where somebody is, for as long as they are signed in.
pub(crate) fn use_caption() {
    let texts = use_texts();
    let place = use_place();
    let mut shown = use_context::<Captioned>().0;
    let caption = use_view(move |world| {
        caption(world, place(), |conversation| {
            conversation.map_or_else(
                || texts.get("common:labels.friends"),
                |conversation| conversation_name(world, conversation, texts),
            )
        })
    });
    use_effect(use_reactive!(|caption| shown.set(caption)));
    use_drop(move || shown.set(None));
}

/// `name_at_home` says what a conversation outside of a space is called, or that none is open.
fn caption(
    world: &World,
    place: Place,
    name_at_home: impl Fn(Option<&Conversation>) -> String,
) -> Caption {
    if let Some(space) = place.space().and_then(|id| world.space(id)) {
        return Caption {
            name: space.space.name.clone(),
            sign: Sign::Space {
                id: space.space.id,
                picture: space.space.icon.clone(),
                color: space.space.avatar_color.clone(),
            },
        };
    }
    let conversation = place.conversation().and_then(|id| world.conversation(id));
    let is_group = conversation.is_some_and(|it| it.owner_id.is_some());
    Caption {
        name: name_at_home(conversation),
        sign: if is_group { Sign::Group } else { Sign::Person },
    }
}

/// The bar that there is now, if any, and how many pixels it takes from the page.
#[derive(Clone, Copy)]
pub(crate) struct Top(Memo<Option<TitleBar>>);

impl Top {
    pub(crate) fn height(self) -> u16 {
        if self.0().is_some() { HEIGHT } else { 0 }
    }
}

/// Has to be there once, around everything.
pub(crate) fn use_top_provider() -> Top {
    use_context_provider(|| Captioned(Signal::new(None)));
    let host = use_host();
    let window = Rc::clone(&host);
    let window = use_watched(move || window.window());
    let bar = use_hook(move || host.title_bar());
    // Nothing is around a call that fills the screen.
    let shown = use_memo(move || bar.filter(|_| window.read().shape != WindowShape::Full));
    use_context_provider(|| Top(shown))
}

/// How many pixels the bar takes from the page at its upper edge.
pub(crate) fn use_top() -> Top {
    use_context()
}

/// The bar, if there is one.
#[component]
pub(crate) fn Bar() -> Element {
    let texts = use_texts();
    let host = use_host();
    let Top(shown) = use_top();
    let caption = use_context::<Captioned>().0;
    let state = Rc::clone(&host);
    let window = use_watched(move || state.window());
    let mut pressed_at = use_signal(|| None::<i64>);
    let Some(bar) = shown() else {
        return rsx! {};
    };
    let menu = Rc::clone(&host);
    let is_in_front = window.read().is_in_front;
    let name = caption
        .read()
        .as_ref()
        .map_or_else(|| texts.get("common:appName"), |it| it.name.clone());
    rsx! {
        div {
            // The buttons are where the system has them, in every language.
            dir: "ltr",
            class: "fixed top-0 left-0 right-0 z-[150] flex bg-surface-base select-none",
            style: "height:{HEIGHT}px",
            div {
                class: "absolute inset-0 flex items-center justify-center",
                onmousedown: move |event| {
                    if event.trigger_button() != Some(MouseButton::Primary) {
                        return;
                    }
                    let now = now_ms();
                    let before = pressed_at.replace(Some(now));
                    if is_double(before, now) {
                        pressed_at.set(None);
                        host.order_window(WindowOrder::Maximize);
                    } else {
                        host.order_window(WindowOrder::Move);
                    }
                },
                oncontextmenu: move |event| {
                    event.prevent_default();
                    event.stop_propagation();
                    menu.order_window(WindowOrder::Menu);
                },
                div {
                    class: "flex items-center gap-1.5 min-w-0 max-w-[50%] text-[13px] font-medium pointer-events-none",
                    class: if is_in_front { "text-txt-secondary" } else { "text-txt-tertiary opacity-60" },
                    Picture { sign: caption.read().as_ref().map(|it| it.sign.clone()), name: name.clone() }
                    span { class: "truncate", dir: "auto", {name} }
                }
            }
            if bar == TitleBar::Whole {
                Buttons { is_in_front, is_maximized: window.read().shape == WindowShape::Maximized }
            }
        }
    }
}

/// Whether a press belongs to the one before it.
const fn is_double(before: Option<i64>, now: i64) -> bool {
    match before {
        Some(before) => now >= before && now - before <= DOUBLE_CLICK,
        None => false,
    }
}

#[component]
fn Picture(#[props(!optional)] sign: Option<Sign>, name: String) -> Element {
    match sign {
        None => rsx! {
            img { class: "w-4 h-4 object-contain", src: "/icons/logo-mark.png", alt: "" }
        },
        Some(Sign::Person) => rsx! {
            Icon { shape: PERSON, size: 16 }
        },
        Some(Sign::Group) => rsx! {
            Icon { shape: shapes::GROUP, size: 16 }
        },
        Some(Sign::Space { id, picture, color }) => rsx! {
            Avatar { picture, name, id: id.to_string(), color, size: 16, family: Family::Space }
        },
    }
}

/// The buttons of the window, where Windows and most desktops of Linux have them.
#[component]
fn Buttons(is_in_front: bool, is_maximized: bool) -> Element {
    let texts = use_texts();
    let host = use_host();
    let (shape, name) = if is_maximized {
        (RESTORE, "native:window.restore")
    } else {
        (MAXIMIZE, "native:window.maximize")
    };
    let buttons = [
        (MINIMIZE, "native:menu.minimize", WindowOrder::Minimize),
        (shape, name, WindowOrder::Maximize),
        (CLOSE, "native:menu.close", WindowOrder::Close),
    ];
    rsx! {
        div {
            class: "relative ml-auto flex h-full",
            class: if is_in_front { "text-txt-secondary" } else { "text-txt-tertiary" },
            for (shape , name , order) in buttons {
                button {
                    key: "{order:?}",
                    r#type: "button",
                    // As in the bar of a system: the keys have their own way to do it.
                    tabindex: "-1",
                    "aria-label": texts.get(name),
                    class: "w-11 h-full flex items-center justify-center transition-colors",
                    class: if order == WindowOrder::Close { "hover:bg-[#cc283a] hover:text-white" } else { "hover:bg-interactive-hover hover:text-txt-primary" },
                    onclick: {
                        let host: Rc<dyn Host> = Rc::clone(&host);
                        move |_| host.order_window(order)
                    },
                    Icon { shape, size: 15 }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use veyvox_domain::ids::ConversationId;

    use super::*;
    use crate::alerts::tests::{GENERAL, GROUP, TALK, world};

    #[rstest]
    #[case::friends(Place::Home(None), "nobody", Sign::Person)]
    #[case::one_person(Place::Home(Some(TALK)), "somebody", Sign::Person)]
    #[case::group(Place::Home(Some(GROUP)), "somebody", Sign::Group)]
    #[case::space_that_is_gone(Place::Space(SpaceId::new(99), None), "nobody", Sign::Person)]
    fn it_says_what_is_open(#[case] place: Place, #[case] name: &str, #[case] sign: Sign) {
        let caption = caption(&world("online"), place, name_at_home);

        assert_eq!((caption.name.as_str(), caption.sign), (name, sign));
    }

    #[rstest]
    #[case(None)]
    #[case(Some(GENERAL))]
    fn it_says_which_space_is_open(#[case] channel: Option<ConversationId>) {
        let place = Place::Space(SpaceId::new(10), channel);

        assert_eq!(caption(&world("online"), place, name_at_home).name, "Team");
    }

    fn name_at_home(conversation: Option<&Conversation>) -> String {
        conversation.map_or("nobody", |_| "somebody").to_owned()
    }

    #[rstest]
    #[case::first(None, 1_000, false)]
    #[case::soon_after(Some(1_000), 1_300, true)]
    #[case::long_after(Some(1_000), 1_500, false)]
    #[case::the_clock_went_back(Some(1_000), 900, false)]
    fn two_quick_presses_are_a_double_click(
        #[case] before: Option<i64>,
        #[case] now: i64,
        #[case] is_one: bool,
    ) {
        assert_eq!(is_double(before, now), is_one);
    }
}
