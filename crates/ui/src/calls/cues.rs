//! The sounds that tell what happens in a call. See `docs/systems/sounds.md`.

use std::collections::BTreeSet;

use veyvox_call::{
    engine::Cue,
    session::{Connection, Session},
};
use veyvox_client::world::World;
use veyvox_domain::ids::UserId;

/// How loud every sound of the app is, in percent, before what somebody chose.
const BASE_VOLUME: u32 = 80;

/// How loud to play a sound of the app, in percent, where somebody chose `chosen`.
pub(crate) fn effect_volume(chosen: u16) -> u16 {
    u16::try_from(BASE_VOLUME * u32::from(chosen) / 100).unwrap_or(u16::MAX)
}

/// What can be heard of a call at one moment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a switch of its own that makes its own sound"
)]
pub(super) struct Moment {
    /// Also while it reconnects: that is nobody leaving.
    is_in_call: bool,
    is_connected: bool,
    is_muted: bool,
    is_deafened: bool,
    has_camera: bool,
    /// Whether this client shares its screen.
    is_sharing: bool,
    others: BTreeSet<UserId>,
    /// Who shares, this client included.
    sharing: BTreeSet<UserId>,
    watchers: BTreeSet<UserId>,
}

impl Moment {
    pub(super) fn of(session: &Session, world: &World) -> Self {
        let me = world.me().id;
        let room = session.room().and_then(|room| world.calls().room(room.id));
        let mut others: BTreeSet<UserId> =
            room.map_or_default(|room| room.people.iter().copied().collect());
        others.extend(session.tracks().map(|it| it.track.user_id));
        others.remove(&me);
        let mut sharing: BTreeSet<UserId> = others
            .iter()
            .filter(|user| session.shares(**user))
            .copied()
            .collect();
        if session.is_sharing() {
            sharing.insert(me);
        }
        let imposed = session.imposed();
        let connection = session.connection();
        Self {
            is_in_call: matches!(connection, Connection::Connected | Connection::Reconnecting),
            is_connected: connection == Connection::Connected,
            is_muted: session.is_muted() || imposed.is_muted,
            is_deafened: session.is_deafened() || imposed.is_deafened,
            has_camera: session.is_camera_on(),
            is_sharing: session.is_sharing(),
            others,
            sharing,
            watchers: session.watchers().cloned().unwrap_or_default(),
        }
    }
}

/// Hears the difference between one moment and the next.
#[derive(Debug, Default)]
pub(super) struct Ears {
    last: Moment,
}

impl Ears {
    /// The sounds of what changed.
    pub(super) fn hear(&mut self, mut now: Moment) -> Vec<Cue> {
        let last = &self.last;
        if now.is_in_call && !now.is_connected {
            // Nobody can say who is there until it is back.
            now.others.clone_from(&last.others);
            now.sharing.clone_from(&last.sharing);
            now.watchers.clone_from(&last.watchers);
        }
        let mut cues = Vec::new();
        if last.is_in_call && now.is_in_call {
            cues.extend(switched(last, &now));
        }
        if last.has_camera != now.has_camera {
            cues.push(if now.has_camera {
                Cue::CameraOn
            } else {
                Cue::CameraOff
            });
        }
        match (last.is_in_call, now.is_in_call) {
            (false, true) => cues.push(Cue::UserJoin),
            (true, false) => cues.push(Cue::Disconnect),
            (true, true) => {
                differ(
                    &last.others,
                    &now.others,
                    Cue::UserJoin,
                    Cue::UserLeave,
                    &mut cues,
                );
                differ(
                    &last.sharing,
                    &now.sharing,
                    Cue::StreamStarted,
                    Cue::StreamEnded,
                    &mut cues,
                );
                // Whoever watched a share that is over did not leave it.
                if last.is_sharing && now.is_sharing {
                    differ(
                        &last.watchers,
                        &now.watchers,
                        Cue::StreamUserJoined,
                        Cue::StreamUserLeft,
                        &mut cues,
                    );
                }
            }
            (false, false) => {}
        }
        self.last = now;
        cues
    }
}

/// Hearing nobody mutes too, and that makes one sound, not two.
const fn switched(last: &Moment, now: &Moment) -> Option<Cue> {
    if last.is_deafened != now.is_deafened {
        return Some(if now.is_deafened {
            Cue::Deafen
        } else {
            Cue::Undeafen
        });
    }
    if last.is_muted != now.is_muted {
        return Some(if now.is_muted { Cue::Mute } else { Cue::Unmute });
    }
    None
}

/// One sound for each who came and each who went.
fn differ(
    last: &BTreeSet<UserId>,
    now: &BTreeSet<UserId>,
    came: Cue,
    went: Cue,
    cues: &mut Vec<Cue>,
) {
    cues.extend(now.difference(last).map(|_| came));
    cues.extend(last.difference(now).map(|_| went));
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOB: UserId = UserId::new(2);
    const EVE: UserId = UserId::new(3);

    fn in_call(others: &[UserId]) -> Moment {
        Moment {
            is_in_call: true,
            is_connected: true,
            others: others.iter().copied().collect(),
            ..Moment::default()
        }
    }

    /// What is heard from one moment to the next.
    fn between(before: Moment, after: Moment) -> Vec<Cue> {
        let mut ears = Ears { last: before };
        ears.hear(after)
    }

    #[test]
    fn whoever_is_there_already_makes_no_sound_when_one_joins() {
        assert_eq!(
            between(Moment::default(), in_call(&[BOB, EVE])),
            [Cue::UserJoin]
        );
        assert_eq!(
            between(in_call(&[BOB]), Moment::default()),
            [Cue::Disconnect]
        );
    }

    #[test]
    fn others_are_heard_coming_and_going() {
        assert_eq!(
            between(in_call(&[]), in_call(&[BOB, EVE])),
            [Cue::UserJoin; 2]
        );
        assert_eq!(between(in_call(&[BOB]), in_call(&[])), [Cue::UserLeave]);
    }

    #[test]
    fn a_reconnect_is_nobody_leaving() {
        let mut ears = Ears {
            last: in_call(&[BOB, EVE]),
        };
        let away = Moment {
            is_connected: false,
            ..in_call(&[])
        };

        assert_eq!(ears.hear(away), []);
        assert_eq!(ears.hear(in_call(&[BOB])), [Cue::UserLeave]);
    }

    #[test]
    fn hearing_nobody_makes_one_sound_although_it_mutes_too() {
        let muted = Moment {
            is_muted: true,
            ..in_call(&[])
        };
        let deafened = Moment {
            is_deafened: true,
            ..muted.clone()
        };

        assert_eq!(between(in_call(&[]), muted.clone()), [Cue::Mute]);
        assert_eq!(between(muted, in_call(&[])), [Cue::Unmute]);
        assert_eq!(between(in_call(&[]), deafened.clone()), [Cue::Deafen]);
        assert_eq!(between(deafened, in_call(&[])), [Cue::Undeafen]);
    }

    #[test]
    fn switching_outside_of_a_call_is_silent() {
        let muted = Moment {
            is_muted: true,
            ..Moment::default()
        };

        assert_eq!(between(Moment::default(), muted), []);
    }

    #[test]
    fn a_share_and_those_who_watch_it_are_heard() {
        let sharing = Moment {
            is_sharing: true,
            sharing: BTreeSet::from([UserId::new(1)]),
            ..in_call(&[BOB])
        };
        let watched = Moment {
            watchers: BTreeSet::from([BOB]),
            ..sharing.clone()
        };

        assert_eq!(
            between(in_call(&[BOB]), sharing.clone()),
            [Cue::StreamStarted]
        );
        assert_eq!(
            between(sharing.clone(), watched.clone()),
            [Cue::StreamUserJoined]
        );
        assert_eq!(between(watched.clone(), sharing), [Cue::StreamUserLeft]);
        assert_eq!(between(watched, in_call(&[BOB])), [Cue::StreamEnded]);
    }

    #[test]
    fn the_camera_is_heard() {
        let on = Moment {
            has_camera: true,
            ..in_call(&[])
        };

        assert_eq!(between(in_call(&[]), on.clone()), [Cue::CameraOn]);
        assert_eq!(between(on, in_call(&[])), [Cue::CameraOff]);
    }

    #[test]
    fn sounds_are_a_little_quieter_than_voices() {
        assert_eq!(effect_volume(100), 80);
        assert_eq!(effect_volume(200), 160);
        assert_eq!(effect_volume(0), 0);
    }
}
