//! The order of the roles of a space. It is the hierarchy: a role ranks above those
//! after it. In the database each has a position of its own, from 1 at the bottom;
//! the role everybody has is not part of the order and stays at 0.

use veyvox_domain::ids::{RoleId, SpaceId};
use veyvox_store::rusqlite::Connection;

use crate::Result;

/// On which side of another role one is put.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Side {
    Above,
    Below,
}

/// The roles of a space, most senior first. A new one at position 0 comes last.
pub(super) fn load_order(connection: &Connection, space_id: SpaceId) -> Result<Vec<RoleId>> {
    let order = connection
        .prepare_cached(
            "SELECT id FROM roles WHERE space_id = ?1 AND id <> ?1 ORDER BY position DESC, created_at, id",
        )?
        .query_map([space_id], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(order)
}

/// Writes the order back as positions without gaps.
pub(super) fn store_order(connection: &Connection, order: &[RoleId]) -> Result<()> {
    let mut statement = connection
        .prepare_cached("UPDATE roles SET position = ?2 WHERE id = ?1 AND position <> ?2")?;
    for (role_id, position) in order.iter().rev().zip(1_i64..) {
        statement.execute((role_id, position))?;
    }
    Ok(())
}

/// Closes the gaps after a role came or went.
pub(super) fn renumber(connection: &Connection, space_id: SpaceId) -> Result<()> {
    store_order(connection, &load_order(connection, space_id)?)
}

/// Moves a role to a position. One above the top is the top.
pub(super) fn move_to(order: &mut Vec<RoleId>, role_id: RoleId, position: usize) {
    order.retain(|other| *other != role_id);
    let position = position.clamp(1, order.len() + 1);
    order.insert(order.len() + 1 - position, role_id);
}

/// The position a role has once it is right next to `anchor`. `None` if there is no
/// such place: next to itself, or below the role everybody has.
pub(super) fn position_next_to(
    order: &[RoleId],
    role_id: RoleId,
    anchor: RoleId,
    side: Side,
    everyone: RoleId,
) -> Option<usize> {
    if role_id == anchor {
        return None;
    }
    if anchor == everyone {
        return (side == Side::Above).then_some(1);
    }

    let mut from_the_bottom = order.iter().rev().filter(|other| **other != role_id);
    let position = from_the_bottom.position(|other| *other == anchor)? + 1;
    Some(match side {
        Side::Above => position + 1,
        Side::Below => position,
    })
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const EVERYONE: RoleId = RoleId::new(1);

    fn order(ids: &[u64]) -> Vec<RoleId> {
        ids.iter().copied().map(RoleId::new).collect()
    }

    #[rstest]
    #[case::to_the_bottom(40, 1, &[30, 20, 10, 40])]
    #[case::up(10, 3, &[40, 10, 30, 20])]
    #[case::to_where_it_is(20, 2, &[40, 30, 20, 10])]
    #[case::above_the_top(10, 99, &[10, 40, 30, 20])]
    fn a_role_moves_and_the_others_keep_their_order(
        #[case] role: u64,
        #[case] position: usize,
        #[case] expected: &[u64],
    ) {
        let mut roles = order(&[40, 30, 20, 10]);

        move_to(&mut roles, RoleId::new(role), position);

        assert_eq!(roles, order(expected));
    }

    #[rstest]
    #[case::above_a_higher_one(10, 30, Side::Above, &[40, 10, 30, 20])]
    #[case::below_a_higher_one(10, 30, Side::Below, &[40, 30, 10, 20])]
    #[case::above_a_lower_one(40, 20, Side::Above, &[30, 40, 20, 10])]
    #[case::below_a_lower_one(40, 20, Side::Below, &[30, 20, 40, 10])]
    #[case::above_everybody(40, 1, Side::Above, &[30, 20, 10, 40])]
    #[case::where_it_is_already(20, 30, Side::Below, &[40, 30, 20, 10])]
    fn a_role_goes_right_next_to_another(
        #[case] role: u64,
        #[case] anchor: u64,
        #[case] side: Side,
        #[case] expected: &[u64],
    ) {
        let mut roles = order(&[40, 30, 20, 10]);
        let (role, anchor) = (RoleId::new(role), RoleId::new(anchor));

        let position = position_next_to(&roles, role, anchor, side, EVERYONE).unwrap();
        move_to(&mut roles, role, position);

        assert_eq!(roles, order(expected));
    }

    #[rstest]
    #[case::itself(20, Side::Above)]
    #[case::below_everybody(1, Side::Below)]
    #[case::a_role_that_is_not_there(99, Side::Above)]
    fn some_places_do_not_exist(#[case] anchor: u64, #[case] side: Side) {
        let roles = order(&[30, 20, 10]);

        let place = position_next_to(&roles, RoleId::new(20), RoleId::new(anchor), side, EVERYONE);

        assert_eq!(place, None);
    }
}
