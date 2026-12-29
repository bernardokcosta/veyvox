//! Whoever says nothing for long is moved to the channel for people who are away.
//!
//! The server knows which channel and after how long, but not who speaks, so every client
//! looks after itself.

use std::time::Duration;

use veyvox_client::world::World;
use veyvox_domain::ids::ConversationId;
use veyvox_protocol::ChannelKind;

/// How often to look.
pub(super) const LOOK_EVERY: Duration = Duration::from_secs(10);

/// What somebody does in a call that shows that they are there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct Doing {
    pub(super) channel: Option<ConversationId>,
    pub(super) is_muted: bool,
    pub(super) is_deafened: bool,
    pub(super) is_speaking: bool,
}

/// Since when somebody did nothing.
#[derive(Debug, Default)]
pub(super) struct Quiet {
    last: Doing,
    since: Duration,
}

impl Quiet {
    pub(super) fn note(&mut self, doing: Doing, now: Duration) {
        if doing != self.last || doing.is_speaking {
            self.last = doing;
            self.since = now;
        }
    }

    /// Where to go because nothing happened for too long.
    pub(super) fn goes_to(&self, world: &World, now: Duration) -> Option<ConversationId> {
        let channel = self.last.channel?;
        let (space, _) = world.channel(channel)?;
        let target = space.space.afk_channel_id?;
        let is_voice = space
            .channels
            .get(&target)
            .is_some_and(|it| it.kind == ChannelKind::Voice);
        let seconds = u64::try_from(space.space.afk_timeout_seconds).ok()?;
        let is_long = now.saturating_sub(self.since) >= Duration::from_secs(seconds);
        (is_voice && target != channel && is_long).then_some(target)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use veyvox_client::world::fixtures::{GENERAL, VOICE, channel, space, with, world};

    use super::*;

    const AWAY: ConversationId = ConversationId::new(22);
    const LONG: Duration = Duration::from_secs(300);
    const IN_CALL: Doing = Doing {
        channel: Some(VOICE),
        is_muted: false,
        is_deafened: false,
        is_speaking: false,
    };

    fn world_with(target: ConversationId) -> World {
        let mut world = world();
        let channels = [
            channel(GENERAL, "text", 0, None),
            channel(VOICE, "voice", 1, None),
            channel(AWAY, "voice", 2, None),
        ];
        let space = with(space(&channels), json!({ "afkChannelId": target }));
        let _ = world.space_joined(serde_json::from_value(space).unwrap());
        world
    }

    #[test]
    fn whoever_is_silent_for_long_is_moved() {
        let mut quiet = Quiet::default();
        quiet.note(IN_CALL, Duration::ZERO);

        let world = world_with(AWAY);
        assert_eq!(
            quiet.goes_to(&world, LONG.saturating_sub(Duration::from_secs(1))),
            None
        );
        assert_eq!(quiet.goes_to(&world, LONG), Some(AWAY));
    }

    #[test]
    fn a_long_speech_is_not_silence() {
        let mut quiet = Quiet::default();
        let speaking = Doing {
            is_speaking: true,
            ..IN_CALL
        };
        quiet.note(speaking, Duration::ZERO);
        quiet.note(speaking, LONG);

        assert_eq!(quiet.goes_to(&world_with(AWAY), LONG), None);
    }

    #[test]
    fn switching_the_microphone_shows_that_somebody_is_there() {
        let mut quiet = Quiet::default();
        quiet.note(IN_CALL, Duration::ZERO);
        let muted = Doing {
            is_muted: true,
            ..IN_CALL
        };
        quiet.note(muted, LONG);

        assert_eq!(quiet.goes_to(&world_with(AWAY), LONG), None);
    }

    #[test]
    fn nobody_is_moved_where_there_is_no_such_voice_channel() {
        let mut quiet = Quiet::default();
        quiet.note(IN_CALL, Duration::ZERO);

        assert_eq!(quiet.goes_to(&world(), LONG), None);
        assert_eq!(quiet.goes_to(&world_with(GENERAL), LONG), None);
        assert_eq!(quiet.goes_to(&world_with(VOICE), LONG), None);
    }

    #[test]
    fn nobody_is_moved_outside_of_a_voice_channel() {
        let mut quiet = Quiet::default();
        quiet.note(Doing::default(), Duration::ZERO);

        assert_eq!(quiet.goes_to(&world_with(AWAY), LONG), None);
    }
}
