//! What an account hears about the instance itself: whether anybody can make a space, and
//! when games or their rooms are different from what somebody asked for.

use std::collections::HashMap;

use veyvox_domain::ids::{ConversationId, SpaceId};
use veyvox_protocol::{ServerEvent, TermsState};

use super::{Need, World};

/// What was heard. The games themselves are asked for by whoever shows them, and again
/// when their number here is another.
#[derive(Debug, Clone, Default)]
pub(super) struct Instance {
    supports_games: bool,
    terms: Option<TermsState>,
    space_creation_open: Option<bool>,
    games: HashMap<SpaceId, u32>,
    rooms: HashMap<ConversationId, u32>,
    /// Sessions of this account before this one.
    sessions: u32,
}

impl Instance {
    pub(super) fn new(supports_games: bool, terms: Option<TermsState>) -> Self {
        Self {
            supports_games,
            terms,
            ..Self::default()
        }
    }

    /// After a break anything can be different.
    pub(super) fn follow(&mut self, before: Self) {
        self.sessions = before.sessions + 1;
        self.games = before.games;
        self.rooms = before.rooms;
    }
}

impl World {
    /// Whether the server has games.
    #[must_use]
    pub const fn supports_games(&self) -> bool {
        self.instance.supports_games
    }

    /// How far the account was with the terms when this session began, or `None` where the
    /// server is from before there were any.
    #[must_use]
    pub const fn terms(&self) -> Option<TermsState> {
        self.instance.terms
    }

    /// Whether everybody can make spaces, not only admins, or `None` as long as nobody said
    /// it.
    #[must_use]
    pub const fn space_creation_open(&self) -> Option<bool> {
        self.instance.space_creation_open
    }

    /// Whether this account can make a space.
    #[must_use]
    pub fn can_create_spaces(&self) -> bool {
        // As it is where nobody changed it. The server refuses it where somebody did.
        self.me.is_admin || self.instance.space_creation_open.unwrap_or(true)
    }

    /// The server said who can make spaces.
    pub const fn space_creation_known(&mut self, is_open: bool) {
        self.instance.space_creation_open = Some(is_open);
    }

    /// Another number each time the app was away for so long that it can have missed something.
    #[must_use]
    pub const fn sessions_turn(&self) -> u32 {
        self.instance.sessions
    }

    /// Another number each time the games that a space offers can be different.
    #[must_use]
    pub fn games_turn(&self, id: SpaceId) -> u32 {
        self.instance.sessions + self.instance.games.get(&id).copied().unwrap_or_default()
    }

    /// Another number each time a room of a game was opened or closed in a call, or
    /// changed in a way the list shows.
    #[must_use]
    pub fn game_rooms_turn(&self, id: ConversationId) -> u32 {
        self.instance.sessions + self.instance.rooms.get(&id).copied().unwrap_or_default()
    }

    /// Gives the event back if it is not about the instance or its games.
    pub(super) fn apply_to_instance(
        &mut self,
        event: ServerEvent,
    ) -> Result<Vec<Need>, Box<ServerEvent>> {
        match event {
            ServerEvent::InstanceSettingsUpdated {
                space_creation_open,
            } => self.instance.space_creation_open = Some(space_creation_open),
            ServerEvent::SpaceGamesUpdated { space_id } => {
                *self.instance.games.entry(space_id).or_default() += 1;
            }
            ServerEvent::GameUpdated {
                channel_id,
                room_list_changed,
                ..
            } => {
                // Everything else in a room only concerns those who play in it.
                if room_list_changed == Some(true) {
                    *self.instance.rooms.entry(channel_id).or_default() += 1;
                }
            }
            event => return Err(Box::new(event)),
        }
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use serde_json::json;

    use super::*;
    use crate::world::tests::{GENERAL, hear, world};

    const SPACE: SpaceId = SpaceId::new(10);

    fn game_updated(room_list_changed: Option<bool>) -> serde_json::Value {
        let mut event = json!({
            "type": "game_updated", "channelId": GENERAL, "gameId": "dice", "roomId": "r1",
        });
        if let Some(changed) = room_list_changed {
            event["roomListChanged"] = json!(changed);
        }
        event
    }

    #[test]
    fn the_games_of_a_space_have_another_number_when_they_change() {
        let mut world = world();
        let before = world.games_turn(SPACE);
        hear(
            &mut world,
            json!({ "type": "space_games_updated", "spaceId": "10" }),
        );

        assert_ne!(world.games_turn(SPACE), before);
        assert_eq!(world.games_turn(SpaceId::new(11)), before);
    }

    #[rstest]
    #[case::opened(Some(true), true)]
    #[case::played(None, false)]
    #[case::told(Some(false), false)]
    fn rooms_have_another_number_only_when_their_list_changes(
        #[case] changed: Option<bool>,
        #[case] is_other: bool,
    ) {
        let mut world = world();
        let before = world.game_rooms_turn(GENERAL);
        hear(&mut world, game_updated(changed));

        assert_eq!(world.game_rooms_turn(GENERAL) != before, is_other);
    }

    #[test]
    fn after_a_break_everything_can_be_different() {
        let mut before = world();
        hear(&mut before, game_updated(Some(true)));
        let turns = (before.games_turn(SPACE), before.game_rooms_turn(GENERAL));
        let session = before.sessions_turn();
        let mut after = world();
        after.follow(before);

        assert_ne!(after.games_turn(SPACE), turns.0);
        assert_ne!(after.game_rooms_turn(GENERAL), turns.1);
        assert_ne!(after.sessions_turn(), session);
    }

    #[test]
    fn whether_spaces_can_be_made_is_known_once_it_changes() {
        let mut world = world();
        assert!(world.supports_games());
        assert_eq!(world.space_creation_open(), None);
        hear(
            &mut world,
            json!({ "type": "instance_settings_updated", "spaceCreationOpen": false }),
        );

        assert_eq!(world.space_creation_open(), Some(false));
    }
}
