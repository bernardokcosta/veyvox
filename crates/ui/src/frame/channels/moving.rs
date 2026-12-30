//! Dragging channels and categories among each other, and people from call to call.

use std::collections::BTreeSet;

use dioxus::prelude::*;
use veyvox_client::world::{
    channel_order::{CategorySpot, ChannelSpot},
    spaces::JoinedSpace,
};
use veyvox_domain::ids::{CategoryId, ConversationId, SpaceId, UserId};
use veyvox_protocol::{ChannelKind, ClientEvent, channels::NewLayout};

use super::Closed;
use crate::{
    account::use_api,
    desk::use_desk,
    layers::{Over, Sorting, use_sorting},
    parts::use_toasts,
    texts::use_texts,
};

/// A row of the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Listed {
    Channel(ConversationId),
    Category(CategoryId),
    /// Somebody in the call of a channel. Nothing goes next to them.
    Person(UserId, ConversationId),
}

/// Where something would go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Target {
    /// A channel.
    Channel(ChannelSpot),
    /// A category with its channels.
    Category(CategorySpot),
    /// Somebody, into another call.
    Call(ConversationId),
}

/// The rows from top to bottom.
fn rows(space: &JoinedSpace, closed: &BTreeSet<CategoryId>) -> Vec<Listed> {
    let mut rows = Vec::new();
    for section in space.sections() {
        let category = section.category.map(|category| category.id);
        rows.extend(category.map(Listed::Category));
        if category.is_none_or(|category| !closed.contains(&category)) {
            rows.extend(section.channels.iter().map(|it| Listed::Channel(it.id)));
        }
    }
    rows
}

/// What a row that is held over another would be dropped on. Above a row is below the one
/// before it, so that there is one line for both.
fn target(over: Over<Listed>, rows: &[Listed]) -> Option<Target> {
    let is_above = over.depth < 0.5;
    let row = rows.iter().position(|row| *row == over.row)?;
    if let Listed::Category(_) = over.held {
        let mut above = rows[..=row].iter().rev();
        let category = above.find_map(|row| match row {
            Listed::Category(id) => Some(*id),
            Listed::Channel(_) | Listed::Person(..) => None,
        })?;
        return Some(Target::Category(
            if is_above && over.row == Listed::Category(category) {
                CategorySpot::Before(category)
            } else {
                CategorySpot::After(category)
            },
        ));
    }
    let before = is_above.then(|| row.checked_sub(1)).flatten();
    let spot = match (before.map_or(over.row, |row| rows[row]), over.row) {
        (Listed::Channel(id), row) if is_above && row == Listed::Channel(id) => {
            ChannelSpot::Before(id)
        }
        (Listed::Channel(id), _) => ChannelSpot::After(id),
        (Listed::Category(id), _) => ChannelSpot::Under(id),
        (Listed::Person(..), _) => return None,
    };
    Some(Target::Channel(spot))
}

/// The call that somebody would be moved to.
fn call_under(over: Over<Listed>, space: &JoinedSpace) -> Option<Target> {
    let (Listed::Person(_, from), Listed::Channel(to)) = (over.held, over.row) else {
        return None;
    };
    let channel = space.channels.get(&to)?;
    (channel.kind == ChannelKind::Voice && to != from).then_some(Target::Call(to))
}

/// The order after the drop, if that is another.
fn dropped(held: Listed, target: Target, space: &JoinedSpace) -> Option<NewLayout> {
    match (held, target) {
        (Listed::Channel(id), Target::Channel(spot)) => space.with_channel_at(id, spot),
        (Listed::Category(id), Target::Category(spot)) => space.with_category_at(id, spot),
        _ => None,
    }
}

pub(crate) type Moving = Sorting<Listed, Target>;

/// Lets somebody drag the channels and categories of a space.
pub(super) fn use_moving(id: SpaceId, closed: Closed) -> Moving {
    let api = use_api();
    let desk = use_desk();
    let toasts = use_toasts();
    let texts = use_texts();
    let layout = move |held, target| {
        let known = desk.known.peek();
        dropped(held, target, known.as_ref()?.space(id)?)
    };
    let find = move |over: Over<Listed>| {
        if let Listed::Person(..) = over.held {
            let known = desk.known.peek();
            return call_under(over, known.as_ref()?.space(id)?);
        }
        let rows = {
            let known = desk.known.peek();
            rows(known.as_ref()?.space(id)?, &closed.peek())
        };
        let target = target(over, &rows)?;
        layout(over.held, target).map(|_| target)
    };
    use_sorting(find, move |(held, target)| {
        if let (Listed::Person(user_id, _), Target::Call(target_channel_id)) = (held, target) {
            desk.say(ClientEvent::VoiceMove {
                user_id,
                target_channel_id,
            });
            return;
        }
        let (Some(api), Some(layout)) = (api.peek().clone(), layout(held, target)) else {
            return;
        };
        desk.change(|world| {
            world.arrange_channels(id, &layout);
            Vec::new()
        });
        desk.spawn(async move {
            if let Err(failure) = api.arrange_channels(id, &layout).await {
                toasts.warn(texts.failure(&failure));
                desk.change(|world| world.space_again(id));
            }
        });
    })
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use veyvox_client::world::fixtures::{BOB, GENERAL, SPACE, VOICE, world};

    use super::*;

    const fn channel(id: u64) -> Listed {
        Listed::Channel(ConversationId::new(id))
    }

    const fn category(id: u64) -> Listed {
        Listed::Category(CategoryId::new(id))
    }

    fn after(id: u64) -> Target {
        Target::Channel(ChannelSpot::After(ConversationId::new(id)))
    }

    fn before(id: u64) -> Target {
        Target::Channel(ChannelSpot::Before(ConversationId::new(id)))
    }

    fn under(id: u64) -> Target {
        Target::Channel(ChannelSpot::Under(CategoryId::new(id)))
    }

    fn category_before(id: u64) -> Target {
        Target::Category(CategorySpot::Before(CategoryId::new(id)))
    }

    fn category_after(id: u64) -> Target {
        Target::Category(CategorySpot::After(CategoryId::new(id)))
    }

    /// 1, a category 10 with 2 and 3, a closed one 20, one 30 with 4.
    const ROWS: [Listed; 7] = [
        channel(1),
        category(10),
        channel(2),
        channel(3),
        category(20),
        category(30),
        channel(4),
    ];

    #[rstest]
    #[case::above_everything(channel(4), channel(1), 0.2, before(1))]
    #[case::above_is_below_the_one_before(channel(4), channel(3), 0.2, after(2))]
    #[case::below(channel(4), channel(3), 0.8, after(3))]
    #[case::above_the_first_of_a_category(channel(4), channel(2), 0.2, under(10))]
    #[case::on_a_category(channel(4), category(10), 0.8, under(10))]
    #[case::above_a_category(channel(4), category(10), 0.2, after(1))]
    #[case::above_a_category_is_in_the_closed_one(channel(1), category(30), 0.2, under(20))]
    #[case::a_category_above(category(30), category(10), 0.2, category_before(10))]
    #[case::a_category_below(category(10), category(20), 0.8, category_after(20))]
    #[case::a_category_on_channels(category(10), channel(4), 0.2, category_after(30))]
    fn a_line_shows_where_it_goes(
        #[case] held: Listed,
        #[case] row: Listed,
        #[case] depth: f64,
        #[case] expected: Target,
    ) {
        assert_eq!(target(Over { held, row, depth }, &ROWS), Some(expected));
    }

    #[test]
    fn somebody_is_moved_only_into_another_call() {
        let world = world();
        let space = world.space(SPACE).unwrap();
        let elsewhere = ConversationId::new(99);
        let call = |from, row| {
            let held = Listed::Person(BOB, from);
            let depth = 0.5;
            call_under(Over { held, row, depth }, space)
        };

        assert_eq!(
            call(elsewhere, Listed::Channel(VOICE)),
            Some(Target::Call(VOICE))
        );
        assert_eq!(call(VOICE, Listed::Channel(VOICE)), None);
        assert_eq!(call(VOICE, Listed::Channel(GENERAL)), None);
        assert_eq!(call(VOICE, category(40)), None);
    }

    #[test]
    fn a_category_does_not_go_above_channels_without_one() {
        let over = Over {
            held: category(10),
            row: channel(1),
            depth: 0.2,
        };
        assert_eq!(target(over, &ROWS), None);
    }
}
