//! What is at the right: the members of a space or of a group. Friends and a conversation with
//! one person have nothing there.

pub(crate) mod group;
pub(crate) mod members;

use dioxus::prelude::*;
use veyvox_client::world::World;
use veyvox_domain::ids::{ConversationId, SpaceId};

use self::{group::Group, members::Members};
use super::edges::Drawer;
use crate::{
    account::use_view,
    host::use_host,
    layers::{Above, Corner, Dragging, Kind},
    layout::use_layout,
    measure,
    parts::{Icon, shapes},
    place::{Place, use_place},
    settings::{Settings, use_settings},
    texts::use_texts,
};

const WIDTH: u16 = 240;
const NARROWEST: u16 = 180;
const WIDEST: u16 = 420;
/// How much wider it gets with an arrow key.
const STEP: i32 = 16;
/// The same with Shift.
const LARGE_STEP: i32 = 4 * STEP;

const HEADING: &str =
    "text-[10.5px] font-bold text-txt-tertiary uppercase tracking-[0.06em] px-2 mb-1";

/// How a row for somebody looks who is in a list.
pub(super) struct Row {
    pub(super) class: &'static str,
    /// How large their picture is.
    pub(super) picture: u16,
}

/// A finger needs more room than a mouse. A row `is_large` if it says what somebody is doing.
pub(super) const fn row(is_pocket: bool, is_large: bool) -> Row {
    let class = match (is_pocket, is_large) {
        (false, true) => "px-2.5 py-2 rounded-[10px] mb-1 glass-pill border-l-2",
        (false, false) => {
            "px-2 py-1.5 rounded-[4px] border-l-2 border-transparent hover:bg-interactive-hover group"
        }
        (true, true) => {
            "px-4 py-2.5 rounded-[10px] mb-1 glass-pill border-l-2 active:bg-interactive-hover"
        }
        (true, false) => {
            "px-4 py-2.5 rounded-[4px] border-l-2 border-transparent active:bg-interactive-hover group"
        }
    };
    Row {
        class,
        picture: if is_pocket { 36 } else { 32 },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shown {
    Members(SpaceId),
    Group(ConversationId),
}

fn shown(world: &World, place: Place) -> Option<Shown> {
    match place {
        Place::Space(id, _) => Some(Shown::Members(id)),
        Place::Home(open) => open
            .and_then(|id| world.conversation(id))
            .filter(|conversation| conversation.owner_id.is_some())
            .map(|group| Shown::Group(group.id)),
    }
}

fn use_shown() -> Option<Shown> {
    let place = use_place();
    use_view(move |world| shown(world, place())).flatten()
}

/// The right column. Where there is no room for a third one it comes out over the
/// conversation, and goes with a tap beside it, Escape, or another conversation.
#[component]
pub(super) fn Right() -> Element {
    let texts = use_texts();
    let layout = use_layout();
    let place = use_place();
    let Drawer(mut is_out) = use_context();
    use_effect(move || {
        let _ = (place(), layout.is_compact());
        is_out.set(false);
    });
    if !layout.is_compact() {
        return rsx! {
            Content {}
        };
    }
    if !is_out() {
        return rsx! {};
    }
    rsx! {
        Above { kind: Kind::Drawer, ondismiss: move |()| is_out.set(false), {VNode::empty()} }
        button {
            r#type: "button",
            tabindex: "-1",
            "aria-label": texts.get("common:actions.close"),
            class: "absolute inset-0 z-[130] bg-black/40 animate-fade-in cursor-default",
            onclick: move |_| is_out.set(false),
        }
        div { class: "absolute inset-y-0 right-0 z-[130] flex max-w-[85%] shadow-elevation-high animate-slide-in-right",
            Content {}
        }
    }
}

#[component]
fn Content() -> Element {
    let layout = use_layout();
    let settings = use_settings();
    let shown = use_shown();
    let is_closed = use_memo(move || !layout.is_compact() && settings.read().is_right_closed);
    if is_closed() {
        return rsx! {};
    }
    match shown {
        Some(Shown::Members(id)) => rsx! {
            // A key counts only in a list: another space is another one from scratch.
            for id in [id] {
                Members { key: "{id}", id }
            }
        },
        Some(Shown::Group(id)) => rsx! {
            for id in [id] {
                Group { key: "{id}", id }
            }
        },
        None => rsx! {},
    }
}

/// Shows and hides what is at the right, if there is something. `has_line` divides it from the
/// buttons before it.
#[component]
pub(crate) fn RightToggle(#[props(default)] has_line: bool) -> Element {
    let texts = use_texts();
    let host = use_host();
    let mut settings = use_settings();
    let layout = use_layout();
    let Drawer(mut is_out) = use_context();
    let is_open = use_memo(move || {
        if layout.is_compact() {
            is_out()
        } else {
            !settings.read().is_right_closed
        }
    });
    let name = texts.get("common:chrome.toggleMemberList");
    if use_shown().is_none() {
        return rsx! {};
    }
    rsx! {
        if has_line {
            div { class: "w-[1px] h-5 bg-border-soft mx-1" }
        }
        button {
            r#type: "button",
            title: "{name}",
            "aria-label": "{name}",
            "aria-pressed": "{is_open}",
            class: "w-8 h-8 flex items-center justify-center transition-colors rounded-[4px] hover:bg-interactive-hover touch:h-10 touch:w-10",
            class: if is_open() { "text-txt-primary" } else { "text-txt-tertiary hover:text-txt-secondary" },
            onclick: move |_| {
                if layout.is_compact() {
                    is_out.toggle();
                    return;
                }
                let is_closed = is_open();
                settings.write().is_right_closed = is_closed;
                settings.peek().save(&*host);
            },
            Icon { shape: shapes::GROUP }
        }
    }
}

/// In whole pixels, which is far less than fits.
#[expect(clippy::cast_possible_truncation, reason = "no window is as wide")]
const fn pixels(length: f64) -> i32 {
    length.round() as i32
}

fn width(settings: &Settings) -> u16 {
    settings
        .right_width
        .unwrap_or(WIDTH)
        .clamp(NARROWEST, WIDEST)
}

/// The width after it was moved by so many pixels.
fn moved(width: u16, by: i32) -> u16 {
    let width = (i32::from(width) + by).clamp(i32::from(NARROWEST), i32::from(WIDEST));
    u16::try_from(width).unwrap_or(WIDTH)
}

/// The column itself. Its left edge changes how wide it is.
#[component]
fn Column(
    /// What the edge is called.
    name: String,
    background: &'static str,
    children: Element,
) -> Element {
    let host = use_host();
    let mut settings = use_settings();
    let current = use_memo(move || width(&settings.read()));
    // Where the mouse was pressed, and how wide the column was then.
    let mut dragged = use_signal(|| None::<(f64, u16)>);
    let save = use_callback(move |width: Option<u16>| {
        settings.write().right_width = width;
        settings.peek().save(&*host);
    });
    let is_dragged = dragged.read().is_some();
    rsx! {
        div { class: "relative flex-shrink-0 {background}", style: "width:{current}px",
            div {
                role: "separator",
                tabindex: "0",
                "aria-orientation": "vertical",
                "aria-label": "{name}",
                "aria-valuemin": "{NARROWEST}",
                "aria-valuemax": "{WIDEST}",
                "aria-valuenow": "{current}",
                "data-drag": "",
                class: "absolute inset-y-0 left-0 z-10 w-1 cursor-col-resize transition-colors outline-none focus-visible:bg-accent-primary/70",
                class: if is_dragged { "bg-accent-primary/70" } else { "hover:bg-accent-primary/40" },
                onmousedown: move |event| {
                    event.prevent_default();
                    dragged.set(Some((measure::point(&event).x, current())));
                },
                ondoubleclick: move |_| save.call(None),
                onkeydown: move |event| {
                    let step = if event.modifiers().shift() { LARGE_STEP } else { STEP };
                    let by = match event.key() {
                        Key::Named(NamedKey::ArrowLeft) => step,
                        Key::Named(NamedKey::ArrowRight) => -step,
                        _ => return,
                    };
                    event.prevent_default();
                    save.call(Some(moved(current(), by)));
                },
            }
            if let Some((from, before)) = dragged() {
                Dragging {
                    cursor: "cursor-col-resize",
                    onmove: move |point: Corner| {
                        let next = moved(before, pixels(from - point.x));
                        if next != *current.peek() {
                            settings.write().right_width = Some(next);
                        }
                    },
                    onend: move |()| {
                        dragged.set(None);
                        let width = settings.peek().right_width;
                        save.call(width);
                    },
                }
            }
            div { class: "h-full overflow-y-auto select-none no-scrollbar border-l border-border-hard",
                {children}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::alerts::tests::{GROUP, TALK, world};

    #[rstest]
    #[case::friends(Place::Home(None), None)]
    #[case::one_person(Place::Home(Some(TALK)), None)]
    #[case::group(Place::Home(Some(GROUP)), Some(Shown::Group(GROUP)))]
    #[case::space(
        Place::Space(SpaceId::new(10), None),
        Some(Shown::Members(SpaceId::new(10)))
    )]
    fn only_spaces_and_groups_have_a_right_column(
        #[case] place: Place,
        #[case] at_right: Option<Shown>,
    ) {
        assert_eq!(shown(&world("online"), place), at_right);
    }

    #[rstest]
    #[case::wider(240, 16, 256)]
    #[case::too_narrow(190, -64, NARROWEST)]
    #[case::too_wide(400, 1000, WIDEST)]
    fn the_column_stays_between_its_limits(
        #[case] before: u16,
        #[case] by: i32,
        #[case] after: u16,
    ) {
        assert_eq!(moved(before, by), after);
    }

    #[test]
    fn a_width_that_was_kept_is_brought_between_the_limits() {
        let settings = Settings {
            right_width: Some(2000),
            ..Settings::default()
        };
        assert_eq!(width(&settings), WIDEST);
        assert_eq!(width(&Settings::default()), WIDTH);
    }
}
