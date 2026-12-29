//! Notifications that nobody needs any more: they saw it here or elsewhere, or the call ended.

use std::{collections::BTreeSet, rc::Rc};

use dioxus::prelude::*;
use veyvox_client::world::World;
use veyvox_domain::ids::ConversationId;

use crate::{
    account::use_view, host::use_host, place::use_place, system::About, watched::use_watched,
};

/// What somebody saw of all conversations.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct Seen {
    unread: BTreeSet<ConversationId>,
    /// The one on the screen, and whether they see that.
    open: Option<ConversationId>,
    is_visible: bool,
}

impl Seen {
    /// Whether whatever was told of a conversation is seen now. `before` is `None` as long as
    /// nobody knew what is unread.
    fn has(&self, id: ConversationId, before: Option<&BTreeSet<ConversationId>>) -> bool {
        // The open one is never unread, also while nobody looks at it.
        if self.open == Some(id) {
            return self.is_visible;
        }
        // One that arrived while the app was closed can be newer than what is known here.
        before.is_none_or(|before| before.contains(&id)) && !self.unread.contains(&id)
    }
}

/// Takes notifications away as soon as somebody saw what they are about.
pub(crate) fn use_withdrawal() {
    let host = use_host();
    let place = use_place();
    let window = use_watched(|| host.window());
    let unread = use_view(World::unread_conversations);
    let ringing = use_view(|world| world.calls().ringing().map(|ring| ring.conversation_id));

    let mut before = use_hook(|| CopyValue::new(None::<BTreeSet<ConversationId>>));
    let taker = Rc::clone(&host);
    use_effect(use_reactive!(|unread| {
        let is_visible = window.read().is_visible;
        let open = place.read().conversation();
        let Some(unread) = unread else {
            return;
        };
        let last = before.replace(Some(unread.clone()));
        let now = Seen {
            unread,
            open,
            is_visible,
        };
        taker.withdraw(Rc::new(move |about| match about {
            About::Message { conversation, .. } => now.has(conversation, last.as_ref()),
            _ => false,
        }));
    }));

    let ringing = ringing.flatten();
    let mut rang = use_hook(|| CopyValue::new(None::<ConversationId>));
    use_effect(use_reactive!(|ringing| {
        let last = rang.replace(ringing);
        if last.is_some() && last != ringing {
            host.withdraw(Rc::new(|about| matches!(about, About::Call(_))));
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: ConversationId = ConversationId::new(1);
    const TWO: ConversationId = ConversationId::new(2);

    fn seen(unread: &[ConversationId], open: Option<ConversationId>, is_visible: bool) -> Seen {
        Seen {
            unread: unread.iter().copied().collect(),
            open,
            is_visible,
        }
    }

    #[test]
    fn what_was_read_elsewhere_is_seen() {
        let before = BTreeSet::from([ONE, TWO]);
        let now = seen(&[TWO], None, false);
        assert!(now.has(ONE, Some(&before)));
        assert!(!now.has(TWO, Some(&before)));
    }

    #[test]
    fn what_this_app_does_not_know_yet_is_not_seen() {
        let now = seen(&[], None, true);
        assert!(!now.has(ONE, Some(&BTreeSet::new())));
        assert!(now.has(ONE, None));
    }

    #[test]
    fn the_open_conversation_is_seen_as_soon_as_somebody_looks() {
        assert!(!seen(&[], Some(ONE), false).has(ONE, None));
        assert!(seen(&[], Some(ONE), true).has(ONE, Some(&BTreeSet::new())));
    }
}
