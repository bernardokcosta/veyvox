//! Moving the channels and categories of a space around.

use veyvox_domain::ids::{CategoryId, ConversationId, SpaceId};
use veyvox_protocol::channels::{CategoryPlace, ChannelPlace, NewLayout};

use super::{Need, World, spaces::JoinedSpace};

/// Where a channel goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelSpot {
    /// Right before another.
    Before(ConversationId),
    /// Right after another.
    After(ConversationId),
    /// Above all others of a category.
    Under(CategoryId),
}

/// Where a category goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CategorySpot {
    /// Right before another.
    Before(CategoryId),
    /// Right after another.
    After(CategoryId),
}

/// The channels of a space under their categories.
type Order = Vec<(Option<CategoryId>, Vec<ConversationId>)>;

fn order(space: &JoinedSpace) -> Order {
    let sections = space.sections().into_iter();
    sections
        .map(|section| {
            let channels = section.channels.iter().map(|channel| channel.id).collect();
            (section.category.map(|category| category.id), channels)
        })
        .collect()
}

fn layout(order: &Order) -> NewLayout {
    let mut channels = Vec::new();
    let mut categories = Vec::new();
    for (category, members) in order {
        if let Some(id) = *category {
            let position = categories.len().try_into().unwrap_or(i64::MAX);
            categories.push(CategoryPlace { id, position });
        }
        channels.extend(members.iter().zip(0..).map(|(id, position)| ChannelPlace {
            id: *id,
            position,
            category_id: *category,
        }));
    }
    NewLayout {
        channels: Some(channels),
        categories: Some(categories),
    }
}

impl JoinedSpace {
    /// The order after a channel was moved. `None` if that changes nothing.
    #[must_use]
    pub fn with_channel_at(&self, id: ConversationId, spot: ChannelSpot) -> Option<NewLayout> {
        let before = order(self);
        let mut after = before.clone();
        for (_, channels) in &mut after {
            channels.retain(|channel| *channel != id);
        }
        let find = |target| {
            after
                .iter()
                .enumerate()
                .find_map(|(section, (_, channels))| {
                    let place = channels.iter().position(|channel| *channel == target)?;
                    Some((section, place))
                })
        };
        let (section, place) = match spot {
            ChannelSpot::Before(target) => find(target)?,
            ChannelSpot::After(target) => {
                let (section, place) = find(target)?;
                (section, place + 1)
            }
            ChannelSpot::Under(category) => {
                let is_it = |(it, _): &(_, _)| *it == Some(category);
                (after.iter().position(is_it)?, 0)
            }
        };
        after[section].1.insert(place, id);
        (after != before).then(|| layout(&after))
    }

    /// The order after a category was moved. `None` if that changes nothing.
    #[must_use]
    pub fn with_category_at(&self, id: CategoryId, spot: CategorySpot) -> Option<NewLayout> {
        let before = order(self);
        let mut after = before.clone();
        let from = after.iter().position(|(it, _)| *it == Some(id))?;
        let moved = after.remove(from);
        let (target, step) = match spot {
            CategorySpot::Before(target) => (target, 0),
            CategorySpot::After(target) => (target, 1),
        };
        let place = after.iter().position(|(it, _)| *it == Some(target))?;
        after.insert(place + step, moved);
        (after != before).then(|| layout(&after))
    }
}

impl World {
    /// Shows the channels of a space in another order, before the server knows.
    pub fn arrange_channels(&mut self, id: SpaceId, layout: &NewLayout) {
        let Some(space) = self.spaces.get_mut(&id) else {
            return;
        };
        for place in layout.channels.iter().flatten() {
            if let Some(channel) = space.channels.get_mut(&place.id) {
                channel.position = place.position;
                channel.category_id = place.category_id;
            }
        }
        for place in layout.categories.iter().flatten() {
            if let Some(category) = space.categories.get_mut(&place.id) {
                category.position = place.position;
            }
        }
    }

    /// Asks how a space really is, when a change that was shown already did not work.
    pub fn space_again(&mut self, id: SpaceId) -> Vec<Need> {
        if self.spaces.contains_key(&id) {
            self.later.insert(id, Vec::new());
            vec![Need::Space(id)]
        } else {
            Vec::new()
        }
    }
}
