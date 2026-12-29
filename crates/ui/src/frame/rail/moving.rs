//! Dragging spaces and folders among each other.

use dioxus::prelude::*;
use veyvox_client::world::{
    World,
    arrangement::{Arrangement, Piece, Side},
};
use veyvox_domain::ids::{ItemId, SpaceId};

use crate::{
    account::use_api,
    desk::use_desk,
    layers::{Over, Sorting, use_row, use_sorting},
    parts::use_toasts,
    texts::use_texts,
};

/// Something that can be dragged, and dropped on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Spot {
    /// Directly in the strip.
    Piece(Piece),
    /// A space in the list of a folder.
    Inside(ItemId, SpaceId),
}

impl Spot {
    const fn piece(self) -> Piece {
        match self {
            Self::Piece(piece) => piece,
            Self::Inside(_, space) => Piece::Space(space),
        }
    }
}

/// Where something would go: on that side of what is there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Target {
    spot: Spot,
    side: Side,
}

/// Before something is after what comes before it, so that there is one line for both.
fn normal<T: Copy + PartialEq>(order: &[T], target: T, side: Side) -> (T, Side) {
    let place = order.iter().position(|it| *it == target);
    match place.and_then(|place| place.checked_sub(1)) {
        Some(before) if side == Side::Before => (order[before], Side::After),
        _ => (target, side),
    }
}

/// What a space or folder that is held over something would be dropped on.
fn target(over: Over<Spot>, now: &Arrangement) -> Option<Target> {
    let half = if over.depth < 0.5 {
        Side::Before
    } else {
        Side::After
    };
    let (spot, side) = match (over.held, over.row) {
        (Spot::Inside(from, _), Spot::Inside(folder, space)) if from == folder => {
            let (space, side) = normal(now.inside(folder), space, half);
            (Spot::Inside(folder, space), side)
        }
        (_, Spot::Inside(..)) => return None,
        (held, Spot::Piece(piece)) => {
            let can_join = matches!(held.piece(), Piece::Space(_)) && held.piece() != piece;
            let side = if can_join && (0.25..=0.75).contains(&over.depth) {
                Side::Into
            } else {
                half
            };
            let order: Vec<_> = now.pieces().collect();
            let (piece, side) = normal(&order, piece, side);
            (Spot::Piece(piece), side)
        }
    };
    let target = Target { spot, side };
    dropped(over.held, target, now).is_some().then_some(target)
}

/// How everything is arranged after the drop, if that is different.
fn dropped(held: Spot, target: Target, now: &Arrangement) -> Option<Arrangement> {
    match (held, target.spot) {
        (Spot::Inside(folder, space), Spot::Inside(_, other)) => {
            now.moved_within(folder, space, target.side, other)
        }
        (held, spot) => now.moved(held.piece(), target.side, spot.piece()),
    }
}

pub(super) type Moving = Sorting<Spot, Target>;

/// Lets somebody drag what is in the strip.
pub(super) fn use_moving() -> Moving {
    let known = use_desk().known;
    let arrange = use_arrange();
    let now = move || known.peek().as_ref().map(Arrangement::of);
    use_sorting(
        move |over| target(over, &now()?),
        move |(held, target)| {
            arrange.call(Callback::new(move |now: Arrangement| {
                dropped(held, target, &now)
            }));
        },
    )
}

/// What a change makes of the arrangement, `None` if there is nothing to change.
pub(crate) type Change = Callback<Arrangement, Option<Arrangement>>;

/// Arranges the strip anew, and tells the server.
pub(crate) fn use_arrange() -> Callback<Change> {
    let api = use_api();
    let desk = use_desk();
    let toasts = use_toasts();
    let texts = use_texts();
    use_callback(move |change: Change| {
        let Some(api) = api.peek().clone() else {
            return;
        };
        let mut made = None;
        desk.change(|world: &mut World| {
            let before = Arrangement::of(world);
            made = change
                .call(before.clone())
                .map(|new| (world.arrange_spaces(&new), before));
            Vec::new()
        });
        let Some((request, before)) = made else {
            return;
        };
        desk.spawn(async move {
            let answer = api.arrange_spaces(&request).await;
            let arranged = answer
                .inspect_err(|failure| toasts.warn(texts.failure(failure)))
                .ok();
            desk.change(|world| {
                if let Some(layout) = arranged {
                    world.spaces_arranged(layout);
                } else {
                    let at = request.updated_at.unwrap_or_default();
                    world.spaces_not_arranged(&before, at);
                }
                Vec::new()
            });
        });
    })
}

/// Something in the strip that can be moved, with the line that shows where another goes.
#[component]
pub(super) fn Movable(
    moving: Moving,
    piece: Piece,
    onmenu: Callback<MouseEvent>,
    children: Element,
) -> Element {
    let spot = Spot::Piece(piece);
    let place = use_row(moving, spot);
    let target = moving.target().filter(|target| target.spot == spot);
    let side = target.map(|target| target.side);
    rsx! {
        div {
            class: "relative w-full flex-shrink-0",
            class: if moving.is_held(spot) { "opacity-50" },
            onmounted: move |event| place.call(event),
            onmousedown: move |event| moving.press(spot, &event),
            oncontextmenu: move |event| onmenu.call(event),
            match side {
                None => rsx! {},
                Some(Side::Before) => rsx! {
                    div { class: "absolute -top-[3px] left-3 right-3 h-[2px] bg-accent-mint rounded-full z-10" }
                },
                // In the middle of the gap to the next one.
                Some(Side::After) => rsx! {
                    div { class: "absolute bottom-[1px] left-3 right-3 h-[2px] bg-accent-mint rounded-full z-10" }
                },
                Some(Side::Into) => {
                    let (size, corners) = match piece {
                        Piece::Space(_) => ("w-11 h-11", "rounded-full"),
                        Piece::Folder(_) => ("w-12 h-12", "rounded-[16px]"),
                    };
                    rsx! {
                        div { class: "absolute inset-x-0 top-0 h-10 flex items-center justify-center pointer-events-none z-10",
                            div { class: "{size} {corners} flex-shrink-0 ring-2 ring-accent-mint/60" }
                        }
                    }
                }
            }
            {children}
        }
    }
}

/// A row in the list of a folder.
#[component]
pub(super) fn MovableInside(
    moving: Moving,
    folder: ItemId,
    space: SpaceId,
    children: Element,
) -> Element {
    let spot = Spot::Inside(folder, space);
    let place = use_row(moving, spot);
    let target = moving.target().filter(|target| target.spot == spot);
    let line = rsx! {
        div { class: "h-0.5 bg-accent-mint rounded-full mx-2.5 my-0.5" }
    };
    rsx! {
        if target.is_some_and(|target| target.side == Side::Before) {
            {line.clone()}
        }
        div {
            class: if moving.is_held(spot) { "opacity-50" },
            onmounted: move |event| place.call(event),
            onmousedown: move |event| moving.press(spot, &event),
            {children}
        }
        if target.is_some_and(|target| target.side == Side::After) {
            {line}
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use veyvox_client::world::arrangement::Arrangement;

    use super::*;

    const FOLDER: u64 = 1 << 40;

    fn space(id: u64) -> Spot {
        Spot::Piece(Piece::Space(SpaceId::new(id)))
    }

    fn folder() -> Spot {
        Spot::Piece(Piece::Folder(ItemId::new(FOLDER)))
    }

    fn inside(id: u64) -> Spot {
        Spot::Inside(ItemId::new(FOLDER), SpaceId::new(id))
    }

    /// 1, a folder with 2 and 3, 4.
    fn now() -> Arrangement {
        Arrangement::new([
            (None, vec![SpaceId::new(1)]),
            (
                Some(ItemId::new(FOLDER)),
                vec![SpaceId::new(2), SpaceId::new(3)],
            ),
            (None, vec![SpaceId::new(4)]),
        ])
    }

    #[rstest]
    #[case::the_top_is_before(space(4), space(1), 0.1, Some((space(1), Side::Before)))]
    #[case::the_top_is_after_the_one_above(space(1), space(4), 0.1, Some((folder(), Side::After)))]
    #[case::the_middle_is_into(space(4), space(1), 0.5, Some((space(1), Side::Into)))]
    #[case::into_a_folder(space(4), folder(), 0.6, Some((folder(), Side::Into)))]
    #[case::the_bottom_is_after(space(1), folder(), 0.9, Some((folder(), Side::After)))]
    #[case::a_folder_goes_into_nothing(folder(), space(4), 0.6, Some((space(4), Side::After)))]
    #[case::where_it_is(space(1), space(1), 0.9, None)]
    #[case::out_of_its_folder(inside(2), space(1), 0.1, Some((space(1), Side::Before)))]
    #[case::within_its_folder(inside(3), inside(2), 0.3, Some((inside(2), Side::Before)))]
    #[case::after_itself(inside(2), inside(3), 0.3, None)]
    #[case::into_the_list_of_a_folder(space(1), inside(2), 0.3, None)]
    fn a_line_shows_where_it_goes(
        #[case] held: Spot,
        #[case] row: Spot,
        #[case] depth: f64,
        #[case] expected: Option<(Spot, Side)>,
    ) {
        let found = target(Over { held, row, depth }, &now());
        assert_eq!(found.map(|target| (target.spot, target.side)), expected);
    }
}
