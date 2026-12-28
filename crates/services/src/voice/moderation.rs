//! What moderators do to others in calls.

use std::sync::Arc;

use veyvox_domain::{
    ids::{ConversationId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::{ChannelKind, ErrorCode, ServerEvent, VoiceStatus};

use super::{
    audience_of, disconnected, is_afk,
    rooms::{Kind, Rooms},
};
use crate::{
    App, Failure, Result, clock,
    facts::{Silence, Space},
    hub::Audience,
};

/// Somebody a moderator acts on.
struct Target {
    room: ConversationId,
    space: Arc<Space>,
    is_extra: bool,
}

impl App {
    /// Mutes or deafens somebody in every call of the space they are in now, until it
    /// is lifted. A bot that is in several channels only in `channel_id`.
    ///
    /// # Errors
    ///
    /// Refuses with `voice_not_connected`, `missing_permission`, `role_hierarchy` or
    /// `voice_not_on_yourself`.
    pub async fn silence(
        &self,
        moderator: UserId,
        user_id: UserId,
        channel_id: Option<ConversationId>,
        silence: Silence,
        on: bool,
    ) -> Result<()> {
        let needed = match silence {
            Silence::Mute => Permissions::MUTE_MEMBERS,
            Silence::Deafen => Permissions::DEAFEN_MEMBERS,
        };
        let target = {
            let rooms = self.voice.rooms.lock();
            self.voice_target(&rooms, moderator, user_id, channel_id, needed)?
        };
        if moderator == user_id {
            return Err(ErrorCode::VoiceNotOnYourself.into());
        }

        let app = self.clone();
        let space_id = target.space.id;
        let seat = (user_id, target.is_extra.then_some(target.room));
        self.store
            .write(move |write| {
                // One table is about people in a space, the other about bots in a channel.
                let (table, place, who, place_id) = match seat.1 {
                    None => ("voice_restrictions", "space_id", "user_id", space_id.get()),
                    Some(room) => ("bot_seat_restrictions", "channel_id", "bot_id", room.get()),
                };
                let place_id = place_id.cast_signed();
                if on {
                    write.execute(
                        &format!(
                            "INSERT INTO {table} ({place}, {who}, restriction_type, moderator_id, created_at) \
                             VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT DO NOTHING"
                        ),
                        (place_id, user_id, silence.as_str(), moderator, clock::now()),
                    )?;
                } else {
                    write.execute(
                        &format!(
                            "DELETE FROM {table} WHERE {place} = ?1 AND {who} = ?2 AND restriction_type = ?3"
                        ),
                        (place_id, user_id, silence.as_str()),
                    )?;
                }

                app.facts
                    .set_silenced(write, space_id, seat, silence, on);
                write.after_commit(move || {
                    let mut rooms = app.voice.rooms.lock();
                    for id in rooms.rooms_in(space_id) {
                        app.update_seat(&mut rooms, id, user_id);
                    }
                });
                Ok::<_, Failure>(())
            })
            .await
    }

    /// Moves somebody into another voice channel of the same space. Camera and screen
    /// are off there.
    ///
    /// # Errors
    ///
    /// Refuses with `voice_not_connected`, `missing_permission`, `role_hierarchy`,
    /// `channel_not_found`, `voice_channel_required`, or `voice_move_forbidden` if they
    /// may not go there or are there.
    pub fn move_in_voice(
        &self,
        moderator: UserId,
        user_id: UserId,
        to: ConversationId,
    ) -> Result<()> {
        let mut rooms = self.voice.rooms.lock();
        let Target {
            room: from, space, ..
        } = self.voice_target(&rooms, moderator, user_id, None, Permissions::MOVE_MEMBERS)?;

        let channel = space.channels.get(&to).ok_or(ErrorCode::ChannelNotFound)?;
        if channel.kind != ChannelKind::Voice {
            return Err(ErrorCode::VoiceChannelRequired.into());
        }
        let needed = Permissions::VIEW_CHANNEL.union(Permissions::CONNECT);
        let may_go = space
            .permissions_in(to, user_id, self.facts.is_admin(user_id))
            .allows(needed);
        let is_there = rooms
            .get(to)
            .is_some_and(|room| room.seat(user_id).is_some());
        if !may_go || is_there {
            return Err(ErrorCode::VoiceMoveForbidden.into());
        }

        self.announce_move(&rooms, &space, user_id, from, to);
        let Some(seat) = self.vacate(&mut rooms, from, user_id) else {
            return Err(ErrorCode::VoiceNotConnected.into());
        };
        rooms.open(to, Kind::Channel(space.id), clock::now());
        // Told first: the device has to know why sound from another channel comes.
        self.hub.tell_session(
            user_id,
            seat.session,
            &ServerEvent::VoiceMoved {
                user_id,
                old_channel_id: from,
                new_channel_id: to,
            },
        );
        self.take_seat(&mut rooms, to, user_id, seat.session, false);
        if let Some(moved) = rooms.get_mut(to).and_then(|room| room.seat_mut(user_id)) {
            moved.status = VoiceStatus {
                is_camera_on: false,
                is_screen_sharing: false,
                game: None,
                ..seat.status
            };
            self.update_allowed(to, moved);
            self.hub.publish(
                &Audience::Channel(to),
                &ServerEvent::VoiceStatusUpdate {
                    user_id,
                    channel_id: to,
                    status: moved.shown_status(),
                },
            );
        }
        Ok(())
    }

    /// Takes somebody out of their call. A bot that is in several channels only out of
    /// `channel_id`.
    ///
    /// # Errors
    ///
    /// Refuses with `voice_not_connected`, `missing_permission`, `role_hierarchy` or
    /// `voice_not_on_yourself`.
    pub fn disconnect_from_voice(
        &self,
        moderator: UserId,
        user_id: UserId,
        channel_id: Option<ConversationId>,
    ) -> Result<()> {
        if moderator == user_id {
            return Err(ErrorCode::VoiceNotOnYourself.into());
        }

        let mut rooms = self.voice.rooms.lock();
        let target = self.voice_target(
            &rooms,
            moderator,
            user_id,
            channel_id,
            Permissions::DISCONNECT_MEMBERS,
        )?;
        let session = self
            .vacate(&mut rooms, target.room, user_id)
            .map(|seat| seat.session);
        if let Some(session) = session {
            self.hub
                .tell_session(user_id, session, &disconnected(user_id, target.room, None));
        }
        Ok(())
    }

    /// Whoever sees both channels hears of a move at once, and not first of somebody
    /// who left.
    fn announce_move(
        &self,
        rooms: &Rooms,
        space: &Space,
        user_id: UserId,
        from: ConversationId,
        to: ConversationId,
    ) {
        let see_new = self.hub.present(&Audience::Channel(to));
        let see_both = self
            .hub
            .present(&Audience::Channel(from))
            .into_iter()
            .filter(|viewer| see_new.contains(viewer))
            .collect();
        let own = space.permissions_in(to, user_id, self.facts.is_admin(user_id));

        self.hub.publish(
            &Audience::Users(see_both),
            &ServerEvent::VoiceRosterMove {
                space_id: space.id,
                user_id,
                old_channel_id: from,
                new_channel_id: to,
                channel_elapsed_seconds: rooms
                    .get(to)
                    .map_or(0, |room| room.elapsed_seconds(clock::now())),
                permission_muted: !own.allows(Permissions::SPEAK) || is_afk(space, to),
            },
        );
    }

    /// Finds whom a moderator means and whether they may.
    fn voice_target(
        &self,
        rooms: &Rooms,
        moderator: UserId,
        user_id: UserId,
        channel_id: Option<ConversationId>,
        needed: Permissions,
    ) -> Result<Target> {
        let extra = channel_id.filter(|id| {
            rooms
                .get(*id)
                .and_then(|room| room.seat(user_id))
                .is_some_and(|seat| seat.is_extra)
        });
        let room = extra
            .or_else(|| rooms.main_room(user_id).map(|(id, _)| id))
            .filter(|id| audience_of(rooms, *id) == Audience::Channel(*id))
            .ok_or(ErrorCode::VoiceNotConnected)?;
        let space = self.channel_with(moderator, room, needed)?;

        let outranks = space
            .standing(moderator, self.facts.is_admin(moderator))
            .can_act_on(space.standing(user_id, self.facts.is_admin(user_id)));
        if moderator != user_id && !outranks {
            return Err(ErrorCode::RoleHierarchy.into());
        }
        Ok(Target {
            room,
            space,
            is_extra: extra.is_some(),
        })
    }
}
