//! The call in a small window over the rest of the app, while one is elsewhere in it.

use dioxus::prelude::*;
use veyvox_client::world::World;
use veyvox_domain::ids::{ConversationId, UserId};

use super::{
    Film, Fit, Participant, participants,
    tiles::{Tile, TileKey, tiles},
    use_call, use_look, use_phone,
};
use crate::{
    account::{Known, use_view},
    bar::use_top,
    frame::use_edges_of_frame,
    layers::{Corner, Dragging, use_layers},
    measure,
    parts::{Face, Icon, shapes},
    place::{place_of, use_place},
    texts::{Texts, use_texts},
    wording::conversation_name,
};

const WIDTH: f64 = 320.0;
const HEIGHT: f64 = 180.0;
const MARGIN: f64 = 16.0;
/// A press that moves less is a click.
const MOVES_FROM: f64 = 5.0;
const EXPAND: &str = "M21 11V3h-8l3.29 3.29-10 10L3 13v8h8l-3.29-3.29 10-10z";

/// Where it can be. Everything is measured from the top left of the window.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Room {
    width: f64,
    height: f64,
    /// Where the bar of the window ends.
    top: f64,
    /// Where the spaces at the left end.
    left: f64,
    /// Where the own area ends, and where it begins from above.
    own: (f64, f64),
    /// How high the field for messages reaches from below, right of the own area.
    floor: f64,
}

impl Room {
    fn furthest_right(self) -> f64 {
        self.width - WIDTH - MARGIN
    }

    fn lowest(self, x: f64) -> f64 {
        let mut bottom = self.height - self.floor;
        if x < self.own.0 {
            bottom = bottom.min(self.own.1);
        }
        bottom - HEIGHT - MARGIN
    }

    /// The nearest place where it hides nothing that is needed.
    fn nearest(self, at: Corner) -> Corner {
        let x = at.x.min(self.furthest_right()).max(self.left + MARGIN);
        let y = at.y.min(self.lowest(x)).max(self.top + MARGIN);
        Corner::new(x, y)
    }

    /// Beside the nearer side, where it is let go.
    fn beside(self, at: Corner) -> Corner {
        let is_left = at.x + WIDTH / 2.0 < self.width / 2.0;
        let x = if is_left { 0.0 } else { self.width };
        self.nearest(Corner::new(x, at.y))
    }

    /// Where it is at first.
    fn first(self) -> Corner {
        self.nearest(Corner::new(self.width, self.height))
    }
}

/// What is worth looking at: what somebody looked at last, then a share, then a camera.
fn best(
    people: &[Participant],
    shown: &[Tile],
    last: Option<TileKey>,
    watches: impl Fn(UserId) -> bool,
) -> Option<Tile> {
    let has_pictures = |tile: &&Tile| {
        if tile.is_screen {
            tile.person.is_own || watches(tile.person.id)
        } else {
            tile.person.has_camera
        }
    };
    let mut rich = shown.iter().filter(has_pictures);
    let last = last.and_then(|last| rich.clone().find(|tile| tile.key() == last));
    let share = || {
        rich.clone()
            .find(|tile| tile.is_screen && !tile.person.is_own)
    };
    // Somebody whose share is there may still have a camera that is worth more than nothing.
    let camera = || {
        let of = |is_own| {
            people
                .iter()
                .find(move |it| it.is_own == is_own && it.has_camera)
        };
        rich.clone()
            .filter(|tile| !tile.is_screen)
            .find(|tile| Some(tile.person.id) == of(false).map(|it| it.id))
    };
    last.or_else(share)
        .or_else(camera)
        .copied()
        .or_else(|| rich.find(|tile| !tile.is_screen).copied())
}

fn name_of_call(world: &World, id: ConversationId, texts: Texts) -> Option<String> {
    if let Some((_, channel)) = world.channel(id) {
        return Some(channel.name.clone());
    }
    let conversation = world.conversation(id)?;
    Some(conversation_name(world, conversation, texts))
}

/// The call, if one is elsewhere and it has something to look at.
#[component]
pub(crate) fn FloatingCall() -> Element {
    let phone = use_phone();
    let look = use_look();
    let place = use_place();
    let known: Known = use_context();
    let mut is_put_away = look.is_put_away;
    let room = use_call(|session| session.room().map(|room| room.id));
    let room = use_memo(use_reactive!(|room| room));
    let is_elsewhere = use_memo(move || {
        room().is_some()
            && place().conversation() != room()
            && !(look.is_full)()
            && phone.choices().read().floats
    });
    // It comes back when one leaves the call again.
    use_effect(move || {
        if is_elsewhere() {
            is_put_away.set(false);
        }
    });
    let mut last = use_signal(|| None::<TileKey>);
    use_effect(move || {
        if let Some(focus) = (look.focus)() {
            last.set(Some(focus));
        }
    });
    let shown = use_memo(move || {
        if !is_elsewhere() || is_put_away() {
            return None;
        }
        let known = known.read();
        let session = phone.session();
        let session = session.read();
        let people = participants(&session, known.as_ref()?);
        let shown = tiles(&people, phone.choices().read().own_view);
        best(&people, &shown, last(), |user| session.watches(user))
    });
    let (Some(tile), Some(id)) = (shown(), room()) else {
        return rsx! {};
    };
    rsx! {
        Floater { tile, id }
    }
}

#[component]
fn Floater(tile: ReadSignal<Tile>, id: ReadSignal<ConversationId>) -> Element {
    let texts = use_texts();
    let layers = use_layers();
    let edges = use_edges_of_frame();
    let look = use_look();
    let top = use_top();
    let known: Known = use_context();
    let mut place = use_place();
    let mut is_put_away = look.is_put_away;
    let room = use_memo(move || {
        let size = layers.size();
        let edges = edges();
        Room {
            width: size.width,
            height: size.height,
            top: top.height().into(),
            left: edges.rail,
            own: (edges.own.0, size.height - edges.own.1),
            floor: edges.floor,
        }
    });
    let mut at = use_signal(|| room.peek().first());
    // Where it was pressed, seen from its corner, and whether it moved since.
    let mut held = use_signal(|| None::<(Corner, bool)>);
    // Something else needs its place now.
    use_effect(move || {
        let next = room().nearest(*at.peek());
        if *at.peek() != next {
            at.set(next);
        }
    });
    let names = use_view(move |world| {
        let face = Face::of(world, [tile().person.id]).pop();
        (
            face.map_or_default(|face| face.name),
            name_of_call(world, id(), texts).unwrap_or_default(),
        )
    });
    let (person, call) = names.unwrap_or_default();
    let person = if tile().person.is_own {
        format!("{person} {}", texts.get("voice:badges.you"))
    } else {
        person
    };
    let is_speaking = use_call(move |session| {
        let it = tile().person;
        session.speaks(it.id) || it.is_own && session.is_speaking()
    });
    let follow = move |mouse: Corner| {
        let Some((offset, has_moved)) = *held.peek() else {
            return;
        };
        let wanted = Corner::new(mouse.x - offset.x, mouse.y - offset.y);
        let from = *at.peek();
        let is_far =
            (wanted.x - from.x).abs() > MOVES_FROM || (wanted.y - from.y).abs() > MOVES_FROM;
        if has_moved || is_far {
            held.set(Some((offset, true)));
            let next = room.peek().nearest(wanted);
            at.set(next);
        }
    };
    let let_go = move |()| {
        let was = held.take();
        match was {
            Some((_, true)) => {
                let next = room.peek().beside(*at.peek());
                at.set(next);
            }
            Some((_, false)) => {
                let there = known
                    .peek()
                    .as_ref()
                    .and_then(|world| place_of(world, *id.peek()));
                if let Some(there) = there {
                    place.set(there);
                }
            }
            None => {}
        }
    };
    let Corner { x, y, .. } = at();
    let is_held = held.read().is_some();
    rsx! {
        div {
            "data-theme": "dark",
            "data-drag": "",
            class: "theme-dark fixed z-[40] overflow-hidden rounded-lg shadow-2xl ring-1 ring-tint/10 bg-surface-base select-none",
            class: if is_held { "cursor-grabbing" } else { "cursor-grab" },
            // They are put together with a space in between.
            style: "width:{WIDTH}px;height:{HEIGHT}px;left:{x}px;top:{y}px;",
            // It glides to its side, and does not lag behind the mouse.
            style: if !is_held { "transition:left 0.2s ease, top 0.2s ease" },
            onmousedown: move |event| {
                let point = measure::point(&event);
                held.set(Some((Corner::new(point.x - x, point.y - y), false)));
            },
            Film { view: tile().view(), fit: Fit::Filled }
            if tile().is_screen {
                div { class: "absolute top-2 left-2 px-1.5 py-0.5 bg-accent-rose rounded text-[11px] font-bold text-white uppercase tracking-wide",
                    {texts.get("voice:badges.live")}
                }
            }
            button {
                r#type: "button",
                "aria-label": texts.get("common:actions.close"),
                class: "absolute top-2 right-2 w-6 h-6 bg-black/60 hover:bg-black/80 rounded-full flex items-center justify-center text-white/80 hover:text-white transition-colors touch-hit",
                onmousedown: move |event| event.stop_propagation(),
                onclick: move |_| is_put_away.set(true),
                Icon { shape: shapes::CLOSE, size: 12 }
            }
            div { class: "absolute bottom-0 left-0 right-0 px-3 py-2 bg-gradient-to-t from-black/70 to-transparent",
                div { class: "flex items-center gap-1.5",
                    span { class: "text-white text-xs font-semibold truncate", {person} }
                    if is_speaking {
                        div { class: "w-2 h-2 rounded-full bg-status-online flex-shrink-0 animate-pulse" }
                    }
                }
                div { class: "text-white/50 text-[10px] truncate", {call} }
            }
            div { class: "absolute bottom-2 right-2 w-5 h-5 flex items-center justify-center text-white/40",
                Icon { shape: EXPAND, size: 14 }
            }
        }
        if is_held {
            Dragging { cursor: "cursor-grabbing", onmove: follow, onend: let_go }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: Room = Room {
        width: 1280.0,
        height: 800.0,
        top: 0.0,
        left: 72.0,
        own: (300.0, 720.0),
        floor: 70.0,
    };

    fn person(id: u64) -> Participant {
        Participant {
            id: UserId::new(id),
            is_own: id == 1,
            is_muted: false,
            is_deafened: false,
            has_camera: false,
            shares_screen: false,
        }
    }

    fn shown(people: &[Participant], last: Option<TileKey>) -> Option<(u64, bool)> {
        let tiles = tiles(people, super::super::OwnView::default());
        let tile = best(people, &tiles, last, |user| user == UserId::new(2))?;
        Some((tile.person.id.get(), tile.is_screen))
    }

    #[test]
    fn it_begins_above_the_field_for_messages() {
        assert_eq!(ROOM.first(), Corner::new(944.0, 534.0));
    }

    #[test]
    fn it_covers_neither_the_spaces_nor_the_own_area() {
        assert_eq!(
            ROOM.nearest(Corner::new(-50.0, 9000.0)),
            Corner::new(88.0, 524.0)
        );
    }

    #[test]
    fn it_goes_to_the_nearer_side() {
        assert_eq!(
            ROOM.beside(Corner::new(500.0, 100.0)),
            Corner::new(944.0, 100.0)
        );
        assert_eq!(
            ROOM.beside(Corner::new(400.0, 100.0)),
            Corner::new(88.0, 100.0)
        );
    }

    #[test]
    fn it_shows_a_watched_share_before_any_camera_and_the_own_one_last() {
        let own = Participant {
            has_camera: true,
            ..person(1)
        };
        let sharing = Participant {
            shares_screen: true,
            ..person(2)
        };
        let filmed = Participant {
            has_camera: true,
            ..person(3)
        };

        assert_eq!(shown(&[own, filmed, sharing], None), Some((2, true)));
        assert_eq!(shown(&[own, filmed], None), Some((3, false)));
        assert_eq!(shown(&[own, person(2)], None), Some((1, false)));
        assert_eq!(shown(&[person(1), person(2)], None), None);
    }

    #[test]
    fn it_stays_with_what_somebody_looked_at() {
        let sharing = Participant {
            shares_screen: true,
            ..person(2)
        };
        let filmed = Participant {
            has_camera: true,
            ..person(3)
        };
        let last = TileKey {
            user: UserId::new(3),
            is_screen: false,
        };

        assert_eq!(shown(&[sharing, filmed], Some(last)), Some((3, false)));
    }
}
