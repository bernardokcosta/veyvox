//! Where somebody stopped reading in a conversation, to be there again when they come back.
//! Only until the app closes: after that, what is new counts more.

use std::{cell::RefCell, collections::HashMap, rc::Rc};

use dioxus::prelude::*;
use veyvox_domain::ids::{ConversationId, MessageId};

/// The first message that was seen, and how far it was below the top of the list.
pub(super) type Position = (MessageId, i32);

/// Where every conversation stands that somebody left somewhere above its end.
#[derive(Clone, Default)]
pub(crate) struct Positions(Rc<RefCell<HashMap<ConversationId, Position>>>);

/// Has to be called once, for whoever is signed in.
pub(crate) fn use_positions_provider() {
    use_context_provider(Positions::default);
}

impl Positions {
    pub(super) fn get(&self, id: ConversationId) -> Option<Position> {
        self.0.borrow().get(&id).copied()
    }

    /// Remembers it, or with `None` that they are at the end.
    pub(super) fn set(&self, id: ConversationId, position: Option<Position>) {
        let mut positions = self.0.borrow_mut();
        match position {
            Some(position) => positions.insert(id, position),
            None => positions.remove(&id),
        };
    }
}

/// In whole pixels, which is far less than fits.
#[expect(clippy::cast_possible_truncation, reason = "no list is as long")]
const fn pixels(length: f64) -> i32 {
    length.round() as i32
}

/// The first of the messages of which something is seen, and where its top is. `edges` says
/// where a message begins and ends, below the top of the list. They come from top to bottom.
/// One that is not drawn is passed over.
pub(super) async fn first_seen<Answer>(
    messages: &[MessageId],
    mut edges: impl FnMut(MessageId) -> Answer,
) -> Option<Position>
where
    Answer: Future<Output = Option<(f64, f64)>>,
{
    let (mut from, mut to) = (0, messages.len());
    let mut first = None;
    while from < to {
        let middle = usize::midpoint(from, to);
        let id = messages[middle];
        match edges(id).await {
            Some((top, end)) if end > 0.0 => {
                first = Some((id, pixels(top)));
                to = middle;
            }
            _ => from = middle + 1,
        }
    }
    first
}

#[cfg(test)]
mod tests {
    use std::future::ready;

    use rstest::rstest;

    use super::*;

    /// Ten messages, each 50 high.
    async fn seen_after(scrolled: f64) -> Option<(u64, i32)> {
        let messages: Vec<_> = (0..10).map(MessageId::new).collect();
        let first = first_seen(&messages, |id| {
            let index = u32::try_from(id.get()).unwrap();
            let top = f64::from(index) * 50.0 - scrolled;
            ready(Some((top, top + 50.0)))
        });
        first.await.map(|(id, top)| (id.get(), top))
    }

    #[rstest]
    #[case::at_the_top(0.0, Some((0, 0)))]
    #[case::in_the_middle_of_one(120.0, Some((2, -20)))]
    #[case::between_two(150.0, Some((3, 0)))]
    #[case::below_all(600.0, None)]
    #[tokio::test]
    async fn the_first_message_that_is_seen_is_found(
        #[case] scrolled: f64,
        #[case] seen: Option<(u64, i32)>,
    ) {
        assert_eq!(seen_after(scrolled).await, seen);
    }

    #[test]
    fn whoever_is_at_the_end_has_no_position() {
        let (positions, id) = (Positions::default(), ConversationId::new(1));
        positions.set(id, Some((MessageId::new(5), -3)));
        assert_eq!(positions.get(id), Some((MessageId::new(5), -3)));
        positions.set(id, None);
        assert_eq!(positions.get(id), None);
    }
}
