//! The roles as they rank, and moving them among each other.

use dioxus::prelude::*;
use veyvox_client::world::World;
use veyvox_domain::{
    ids::{RoleId, SpaceId},
    permissions::HierarchyStanding,
};
use veyvox_protocol::spaces::ChangeRole;

use crate::{
    account::{use_api, use_view},
    layers::{Over, Sorted, use_row, use_sorting},
    layout::use_layout,
    parts::{Drawn, Icon, shapes::LOCK},
    texts::use_texts,
};

/// A role in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    id: RoleId,
    name: String,
    color: String,
    position: i64,
    is_everyone: bool,
    /// One may change it, as far as ranks go.
    is_mine: bool,
}

fn rows(world: &World, space: SpaceId) -> Option<(Vec<Row>, HierarchyStanding)> {
    let space = world.space(space)?;
    let rows = space.ranked_roles().into_iter().map(|role| Row {
        id: role.id,
        name: role.name.clone(),
        color: role.color.clone(),
        position: role.position,
        is_everyone: role.is_everyone,
        is_mine: world.outranks_role(space, role.id),
    });
    Some((rows.collect(), world.standing(space, world.me().id)))
}

/// Where a role goes, counted from the highest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Move {
    from: usize,
    to: usize,
}

impl Move {
    /// What the server is told: the role in whose place it goes is what somebody saw, also
    /// when the list was out of date.
    fn change(self, rows: &[Row]) -> Option<ChangeRole> {
        let there = rows.get(self.to)?;
        let mut change = ChangeRole {
            position: Some(there.position),
            ..ChangeRole::default()
        };
        if self.to < self.from {
            change.above = Some(there.id.to_string());
        } else {
            change.below = Some(there.id.to_string());
        }
        Some(change)
    }

    /// The roles afterwards.
    fn apply(self, rows: &[Row]) -> Vec<Row> {
        let mut rows = rows.to_vec();
        let position = rows[self.to].position;
        let role = rows.remove(self.from);
        rows.insert(self.to, Row { position, ..role });
        rows
    }

    /// Whether one may do it: neither the role nor its new place is above oneself, and the
    /// role that everybody has stays the last.
    fn is_allowed(self, rows: &[Row], me: HierarchyStanding) -> bool {
        let can_take = |index: usize| {
            let row = rows.get(index).filter(|row| !row.is_everyone);
            row.is_some_and(|row| me.can_manage_role_at(row.position))
        };
        self.from != self.to && can_take(self.from) && can_take(self.to)
    }
}

/// Where a line shows that a role goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Target {
    go: Move,
    row: RoleId,
    is_below: bool,
}

/// What a role that is held over a row would be dropped on.
fn target(over: Over<RoleId>, rows: &[Row], me: HierarchyStanding) -> Option<Target> {
    let index = |id: RoleId| rows.iter().position(|row| row.id == id);
    let (from, row) = (index(over.held)?, index(over.row)?);
    let is_below = over.depth >= 0.5;
    let gap = if is_below { row + 1 } else { row };
    let to = if gap > from { gap - 1 } else { gap };
    let go = Move { from, to };
    go.is_allowed(rows, me).then_some(Target {
        go,
        row: over.row,
        is_below,
    })
}

/// Every role, the highest first.
#[component]
pub(super) fn Order(space: SpaceId, onopen: Callback<RoleId>) -> Element {
    let texts = use_texts();
    let api = use_api();
    // Shown before the server says so, until something else is known.
    let mut moved = use_signal(|| None::<Vec<Row>>);
    let mut refused = use_signal(|| None::<(RoleId, String)>);
    // For whoever cannot see where the role went.
    let mut told = use_signal(String::new);
    let known = use_view(move |world| rows(world, space)).flatten();
    let known = use_memo(use_reactive!(|known| known));
    use_effect(move || {
        let _ = known.read();
        moved.set(None);
    });
    let shown = move || {
        let (rows, me) = known()?;
        Some((moved().unwrap_or(rows), me))
    };
    let go = use_callback(move |go: Move| {
        let Some((rows, me)) = shown().filter(|_| moved.peek().is_none()) else {
            return;
        };
        let Some(api) = api.peek().clone().filter(|_| go.is_allowed(&rows, me)) else {
            return;
        };
        let Some(change) = go.change(&rows) else {
            return;
        };
        let role = rows[go.from].id;
        refused.set(None);
        let movable = rows.iter().filter(|row| !row.is_everyone).count();
        told.set(texts.fill(
            "spaces:roles.reorder.moved",
            &[
                ("name", &rows[go.from].name),
                ("position", &(go.to + 1)),
                ("total", &movable),
            ],
        ));
        moved.set(Some(go.apply(&rows)));
        spawn(async move {
            if let Err(failure) = api.change_role(space, role, &change).await {
                moved.set(None);
                told.set(String::new());
                refused.set(Some((role, texts.failure(&failure))));
            }
        });
    });
    let sorting = use_sorting(
        move |over| {
            let (rows, me) = shown()?;
            target(over, &rows, me)
        },
        move |(_, target): (RoleId, Target)| go.call(target.go),
    );
    let Some((rows, me)) = shown() else {
        return rsx! {};
    };
    rsx! {
        div {
            class: "space-y-0.5",
            onmousemove: move |event| sorting.follow(&event),
            for (index , row) in rows.iter().cloned().enumerate() {
                {
                    let up = Move { from: index, to: index.wrapping_sub(1) };
                    let down = Move { from: index, to: index + 1 };
                    let line = sorting.target().filter(|target| target.row == row.id);
                    let problem = refused().filter(|(id, _)| *id == row.id);
                    rsx! {
                        div { key: "{row.id}",
                            RoleRow {
                                sorting,
                                can_go_up: up.is_allowed(&rows, me),
                                can_go_down: down.is_allowed(&rows, me),
                                line: line.map(|target| target.is_below),
                                onopen,
                                onup: move |()| go.call(up),
                                ondown: move |()| go.call(down),
                                row,
                            }
                            if let Some((_, problem)) = problem {
                                div {
                                    role: "alert",
                                    class: "mx-2 mt-1 mb-1.5 px-2.5 py-1.5 bg-accent-rose/10 border border-accent-rose/30 rounded text-txt-danger text-[13px]",
                                    {problem}
                                }
                            }
                        }
                    }
                }
            }
        }
        div { role: "status", "aria-live": "polite", class: "sr-only", {told} }
        Sorted { sorting }
    }
}

#[component]
fn RoleRow(
    row: Row,
    sorting: crate::layers::Sorting<RoleId, Target>,
    can_go_up: bool,
    can_go_down: bool,
    /// Where the role goes that is held: below this one, or above it.
    #[props(!optional)]
    line: Option<bool>,
    onopen: Callback<RoleId>,
    onup: Callback<()>,
    ondown: Callback<()>,
) -> Element {
    const DOTS: &str = "M7.4 6a1.6 1.6 0 103.2 0a1.6 1.6 0 10-3.2 0zM13.4 6a1.6 1.6 0 103.2 0a1.6 1.6 0 10-3.2 0zM7.4 12a1.6 1.6 0 103.2 0a1.6 1.6 0 10-3.2 0zM13.4 12a1.6 1.6 0 103.2 0a1.6 1.6 0 10-3.2 0zM7.4 18a1.6 1.6 0 103.2 0a1.6 1.6 0 10-3.2 0zM13.4 18a1.6 1.6 0 103.2 0a1.6 1.6 0 10-3.2 0z";
    const UP: &str = "M5 15l7-7 7 7";
    const DOWN: &str = "M19 9l-7 7-7-7";
    const OPEN: &str = "M9 5l7 7-7 7";
    const STEP: &str = "w-10 h-10 desktop:w-6 desktop:h-6 touch:w-10 touch:h-10 flex items-center justify-center rounded text-txt-tertiary hover:text-txt-primary hover:bg-tint/[0.06] transition-colors disabled:opacity-30 disabled:cursor-default";
    let texts = use_texts();
    let id = row.id;
    let place = use_row(sorting, id);
    let named = [("name", &row.name as &dyn std::fmt::Display)];
    let can_move = row.is_mine && !row.is_everyone;
    let locked = texts.fill("spaces:roles.reorder.locked", &named);
    let is_pocket = use_layout().is_pocket();
    rsx! {
        div {
            class: "relative flex items-center gap-1.5 rounded hover:bg-interactive-hover transition-colors cursor-pointer group/role pr-2",
            class: if is_pocket { "pl-3" } else { "pl-1" },
            class: if sorting.is_held(id) { "opacity-50" },
            onmounted: move |event| place.call(event),
            onmousedown: move |event| {
                if can_move && !is_pocket {
                    sorting.press(id, &event);
                }
            },
            onclick: move |_| onopen.call(id),
            if let Some(is_below) = line {
                div {
                    class: "absolute left-2 right-2 h-[2px] bg-accent-mint rounded-full z-10",
                    class: if is_below { "-bottom-[2px]" } else { "-top-[2px]" },
                }
            }
            div {
                class: "w-6 h-6 flex-shrink-0 items-center justify-center",
                class: if is_pocket { "hidden" } else { "flex" },
                if can_move {
                    button {
                        r#type: "button",
                        class: "w-6 h-6 flex items-center justify-center rounded text-txt-tertiary hover:text-txt-secondary cursor-grab transition-colors touch-hit",
                        "aria-label": texts.fill("spaces:roles.reorder.handle", &named),
                        title: texts.get("spaces:roles.reorder.handleHint"),
                        onclick: move |event| event.stop_propagation(),
                        onkeydown: move |event| {
                            let step = match event.key() {
                                Key::Named(NamedKey::ArrowUp) => onup,
                                Key::Named(NamedKey::ArrowDown) => ondown,
                                _ => return,
                            };
                            event.prevent_default();
                            step.call(());
                        },
                        Icon { shape: DOTS, size: 14 }
                    }
                } else if !row.is_everyone {
                    span { title: locked.clone(),
                        Icon { shape: LOCK, size: 12, class: "text-txt-tertiary opacity-70 flex-shrink-0" }
                    }
                }
            }
            div { class: "flex-1 min-w-0 flex items-center gap-2.5 py-2 touch:min-h-10",
                span { class: "w-3 h-3 rounded-full flex-shrink-0", style: "background-color:{row.color}" }
                span { class: "text-sm text-txt-primary truncate",
                    if row.is_everyone {
                        "@everyone"
                    } else {
                        {row.name.clone()}
                    }
                }
            }
            div {
                class: "flex items-center flex-shrink-0",
                class: if !is_pocket { "opacity-0 group-hover/role:opacity-100 transition-opacity touch:opacity-100" },
                if can_move {
                    button {
                        r#type: "button",
                        class: STEP,
                        "aria-label": texts.fill("spaces:roles.reorder.up", &named),
                        disabled: !can_go_up,
                        onclick: move |event| {
                            event.stop_propagation();
                            onup.call(());
                        },
                        Drawn { shape: UP, size: 14 }
                    }
                    button {
                        r#type: "button",
                        class: STEP,
                        "aria-label": texts.fill("spaces:roles.reorder.down", &named),
                        disabled: !can_go_down,
                        onclick: move |event| {
                            event.stop_propagation();
                            ondown.call(());
                        },
                        Drawn { shape: DOWN, size: 14 }
                    }
                } else if is_pocket && !row.is_everyone {
                    span { class: "w-20 flex items-center justify-center", title: locked,
                        Icon { shape: LOCK, size: 12, class: "text-txt-tertiary opacity-70 flex-shrink-0" }
                    }
                }
            }
            Drawn {
                shape: OPEN,
                size: 16,
                class: "text-txt-tertiary group-hover/role:text-txt-secondary transition-colors flex-shrink-0",
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use veyvox_domain::permissions::Authority;

    use super::*;

    const EVERYONE: u64 = 1;

    /// Roles 14, 13, 12, 11 with the positions 4 to 1, and the one everybody has.
    fn list() -> Vec<Row> {
        let row = |id: u64, position: i64| Row {
            id: RoleId::new(id),
            name: String::new(),
            color: String::new(),
            position,
            is_everyone: id == EVERYONE,
            is_mine: true,
        };
        vec![
            row(14, 4),
            row(13, 3),
            row(12, 2),
            row(11, 1),
            row(EVERYONE, 0),
        ]
    }

    fn me(top_position: i64) -> HierarchyStanding {
        HierarchyStanding {
            authority: Authority::Member,
            top_position,
        }
    }

    fn over(held: u64, row: u64, depth: f64) -> Over<RoleId> {
        Over {
            held: RoleId::new(held),
            row: RoleId::new(row),
            depth,
        }
    }

    #[rstest]
    #[case::above_a_higher_one(11, 13, 0.2, Some(1))]
    #[case::below_a_higher_one(11, 13, 0.8, Some(2))]
    #[case::below_a_lower_one(13, 11, 0.8, Some(3))]
    #[case::where_it_is(12, 13, 0.8, None)]
    #[case::itself(12, 12, 0.2, None)]
    #[case::below_everybody(12, EVERYONE, 0.8, None)]
    fn a_role_goes_where_the_line_is(
        #[case] held: u64,
        #[case] row: u64,
        #[case] depth: f64,
        #[case] to: Option<usize>,
    ) {
        let found = target(over(held, row, depth), &list(), me(9));
        assert_eq!(found.map(|target| target.go.to), to);
    }

    #[rstest]
    #[case::not_above_oneself(11, 13, 0.2, false)]
    #[case::right_below(11, 13, 0.8, true)]
    #[case::not_ones_own(13, 11, 0.8, false)]
    fn nobody_moves_what_is_not_below_them(
        #[case] held: u64,
        #[case] row: u64,
        #[case] depth: f64,
        #[case] is_allowed: bool,
    ) {
        let found = target(over(held, row, depth), &list(), me(3));
        assert_eq!(found.is_some(), is_allowed);
    }

    #[test]
    fn the_server_is_told_the_role_that_was_there() {
        let up = Move { from: 3, to: 1 }.change(&list()).unwrap();
        assert_eq!((up.above.as_deref(), up.position), (Some("13"), Some(3)));
        let down = Move { from: 0, to: 2 }.change(&list()).unwrap();
        assert_eq!(
            (down.below.as_deref(), down.position),
            (Some("12"), Some(2))
        );
    }

    #[test]
    fn a_move_shows_at_once() {
        let ids = |rows: Vec<Row>| rows.iter().map(|row| row.id.get()).collect::<Vec<_>>();
        let moved = Move { from: 3, to: 1 }.apply(&list());
        assert_eq!(ids(moved), [14, 11, 13, 12, EVERYONE]);
    }
}
