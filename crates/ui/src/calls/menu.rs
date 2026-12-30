//! What can be done with somebody in a call: moderating them, and how they are heard here.

use std::rc::Rc;

use dioxus::prelude::*;
use veyvox_client::world::World;
use veyvox_domain::{
    ids::{ConversationId, UserId},
    permissions::Permissions,
};
use veyvox_protocol::{ChannelKind, ClientEvent, VoiceRestriction, media::Source};

use super::{Phone, use_phone};
use crate::{
    desk::{Desk, use_desk},
    layers::Item,
    parts::{Icon, Slider, shapes},
    texts::{Texts, use_texts},
};

const MICROPHONE: &str = "M12 14c1.66 0 3-1.34 3-3V5c0-1.66-1.34-3-3-3S9 3.34 9 5v6c0 1.66 1.34 3 3 3zM17 11c0 2.76-2.24 5-5 5s-5-2.24-5-5H5c0 3.53 2.61 6.43 6 6.92V21h2v-3.08c3.39-.49 6-3.39 6-6.92h-2z";
const MOVE: &str = "M14 4l2.29 2.29-2.88 2.88 1.42 1.42 2.88-2.88L20 10V4h-6zM10 4H4v6l2.29-2.29 4.71 4.7V20h2v-8.41l-5.29-5.3L10 4z";
const SPEAKER: &str = "M3 9v6h4l5 5V4L7 9H3z";
/// How far the volume of somebody goes, in percent.
const LOUDEST: f64 = veyvox_call::settings::MOST_VOLUME as f64;

/// What a moderator can do with somebody in one voice channel.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct Moderation {
    /// Whether they are muted, if that can be changed.
    mute: Option<bool>,
    deafen: Option<bool>,
    can_disconnect: bool,
    /// The channels they can be moved to.
    targets: Vec<(ConversationId, String)>,
    /// A bot has a seat in several channels, so it has to be said which one is meant.
    seat: Option<ConversationId>,
}

impl Moderation {
    /// The server asks for the rights in the channel they are in, and not in the space.
    fn of(world: &World, user: UserId, place: ConversationId) -> Self {
        let Some((space, channel)) = world.channel(place) else {
            return Self::default();
        };
        if !world.outranks(space, user) {
            return Self::default();
        }
        let rights = channel.my_permissions.unwrap_or(space.my_permissions);
        let is_bot = world.person(user).is_some_and(|person| person.is_bot);
        let VoiceRestriction {
            space_muted,
            space_deafened,
            ..
        } = world.calls().restriction(space.id(), user, place);
        // The program of a bot chooses its channels itself.
        let can_move = rights.contains(Permissions::MOVE_MEMBERS) && !is_bot;
        let sections = space.sections();
        let channels = sections.iter().flat_map(|section| &section.channels);
        let targets = channels
            .filter(|it| can_move && it.kind == ChannelKind::Voice && it.id != place)
            .map(|it| (it.id, it.name.clone()))
            .collect();
        Self {
            mute: rights
                .contains(Permissions::MUTE_MEMBERS)
                .then_some(space_muted),
            deafen: rights
                .contains(Permissions::DEAFEN_MEMBERS)
                .then_some(space_deafened),
            can_disconnect: rights.contains(Permissions::DISCONNECT_MEMBERS),
            targets,
            seat: is_bot.then_some(place),
        }
    }
}

/// Whether somebody can be dragged out of a voice channel into another.
pub(crate) fn can_move(world: &World, user: UserId, from: ConversationId) -> bool {
    world.channel(from).is_some_and(|(space, channel)| {
        let rights = channel.my_permissions.unwrap_or(space.my_permissions);
        let is_bot = world.person(user).is_some_and(|person| person.is_bot);
        rights.contains(Permissions::MOVE_MEMBERS) && !is_bot && world.outranks(space, user)
    })
}

/// Makes the menus of people in calls.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct PersonMenu {
    desk: Desk,
    phone: Phone,
    texts: Texts,
}

pub(crate) fn use_person_menu() -> PersonMenu {
    PersonMenu {
        desk: use_desk(),
        phone: use_phone(),
        texts: use_texts(),
    }
}

impl PersonMenu {
    /// Everything that can be done with somebody in a voice channel or a direct call.
    /// Nothing with oneself.
    pub(crate) fn items(self, user: UserId, place: ConversationId) -> Vec<Item> {
        let known = self.desk.known.peek();
        let Some(world) = known.as_ref().filter(|world| world.me().id != user) else {
            return Vec::new();
        };
        let mut items = self.moderation(user, Moderation::of(world, user, place));
        items.push(Item::Line);
        items.extend(self.camera(user));
        items.push(Item::Line);
        items.push(self.silence(user));
        items.push(Item::Line);
        items.push(Item::Own(Rc::new(move |_| {
            rsx! {
                PersonVolume { phone: self.phone, user }
            }
        })));
        items
    }

    fn moderation(self, user: UserId, can: Moderation) -> Vec<Item> {
        let act = move |key: &str, icon: &'static str, event: ClientEvent| {
            let label = self.texts.get(key);
            crate::layers::action(label, icon, move || self.desk.say(event.clone()))
        };
        let seat = can.seat;
        let mut items = Vec::new();
        if let Some(is_muted) = can.mute {
            let key = if is_muted {
                "voice:moderation.spaceUnmute"
            } else {
                "voice:moderation.spaceMute"
            };
            let event = ClientEvent::VoiceSpaceMute {
                user_id: user,
                muted: !is_muted,
                channel_id: seat,
            };
            items.push(act(key, MICROPHONE, event).crossed_if(is_muted));
        }
        if let Some(is_deafened) = can.deafen {
            let key = if is_deafened {
                "voice:moderation.spaceUndeafen"
            } else {
                "voice:moderation.spaceDeafen"
            };
            let event = ClientEvent::VoiceSpaceDeafen {
                user_id: user,
                deafened: !is_deafened,
                channel_id: seat,
            };
            items.push(act(key, shapes::HEADPHONES, event).crossed_if(is_deafened));
        }
        if can.can_disconnect {
            let event = ClientEvent::VoiceDisconnect {
                user_id: user,
                channel_id: seat,
            };
            items.push(Item::Line);
            items.push(act("voice:moderation.disconnect", shapes::HANG_UP, event).danger());
        }
        if !can.targets.is_empty() {
            let targets = can.targets.into_iter().map(|(target_channel_id, name)| {
                let event = ClientEvent::VoiceMove {
                    user_id: user,
                    target_channel_id,
                };
                crate::layers::action(name, shapes::VOICE, move || self.desk.say(event.clone()))
            });
            items.push(Item::Line);
            items.push(Item::More {
                label: self.texts.get("voice:moderation.moveTo"),
                icon: Some(MOVE),
                items: targets.collect(),
            });
        }
        items
    }

    /// Closes their camera here, or opens it again.
    fn camera(self, user: UserId) -> Option<Item> {
        let session = self.phone.session();
        let session = session.peek();
        session
            .tracks()
            .find(|it| it.track.user_id == user && it.track.source == Source::Camera)?;
        let is_closed = session.is_camera_closed(user);
        let key = if is_closed {
            "voice:participantMenu.watchCamera"
        } else {
            "voice:participantMenu.stopWatchingCamera"
        };
        let item = crate::layers::action(self.texts.get(key), shapes::CAMERA, move || {
            self.phone
                .act(|session, now| session.close_camera_of(user, !is_closed, now));
        });
        // Without any cameras it changes nothing whether this one is closed.
        let has_no_cameras = session.settings().receive == veyvox_call::Receive::Audio;
        Some(item.crossed_if(!is_closed).off_if(has_no_cameras))
    }

    fn silence(self, user: UserId) -> Item {
        let phone = self.phone;
        Item::Check {
            label: self.texts.get("voice:participantMenu.muteUser"),
            is_on: Memo::new(move || phone.session().read().is_silenced(user)),
            act: Rc::new(move |is_on| phone.act(|session, _| session.silence(user, is_on))),
        }
    }
}

/// How loud somebody is here.
#[component]
fn PersonVolume(phone: Phone, user: UserId) -> Element {
    let texts = use_texts();
    let volume = use_memo(move || phone.session().read().settings().volume_of(user));
    rsx! {
        VolumeLine {
            title: texts.get("voice:participantMenu.userVolume"),
            volume: volume(),
            onchange: move |volume| phone.set(|settings| settings.set_volume_of(user, volume)),
        }
    }
}

/// A volume in a menu, in percent.
#[component]
pub(super) fn VolumeLine(title: String, volume: u16, onchange: Callback<u16>) -> Element {
    let texts = use_texts();
    rsx! {
        div { class: "p-3",
            div { class: "text-xs text-txt-tertiary mb-2 font-medium uppercase tracking-wider",
                {title.clone()}
            }
            div { class: "flex items-center gap-2",
                Icon {
                    shape: SPEAKER,
                    size: 16,
                    class: "text-txt-tertiary flex-shrink-0",
                }
                Slider {
                    class: "flex-1 min-w-0",
                    value: f64::from(volume),
                    max: LOUDEST,
                    name: title,
                    onchange: move |volume: f64| onchange.call(percent(volume)),
                }
                span { class: "text-xs text-txt-secondary min-w-[32px] flex-shrink-0 text-right",
                    {texts.percent(u64::from(volume))}
                }
            }
        }
    }
}

/// What a slider says that goes from nothing to a few hundred percent.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the slider has no values that do not fit"
)]
pub(crate) fn percent(value: f64) -> u16 {
    value.round().clamp(0.0, f64::from(u16::MAX)) as u16
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use veyvox_client::world::fixtures::{BOB, ME, VOICE, channel, hear, space, with, world};

    use super::*;

    /// The world of the tests, in which this account owns the space and may do this in the
    /// voice channel.
    fn world_with(rights: Permissions) -> World {
        let mut world = world();
        let mut space = space(&[]);
        space["ownerId"] = json!(ME);
        hear(
            &mut world,
            json!({ "type": "space_updated", "space": space }),
        );
        let voice = with(
            channel(VOICE, "voice", 1, Some("40")),
            json!({ "myPermissions": rights.bits().to_string() }),
        );
        hear(
            &mut world,
            json!({ "type": "channel_updated", "channel": voice, "spaceId": "10" }),
        );
        world
    }

    #[test]
    fn nobody_moderates_without_the_right_to() {
        let world = world_with(Permissions::CONNECT);

        assert_eq!(Moderation::of(&world, BOB, VOICE), Moderation::default());
        assert!(!can_move(&world, BOB, VOICE));
    }

    #[test]
    fn each_right_offers_its_own() {
        let world = world_with(Permissions::MUTE_MEMBERS | Permissions::DISCONNECT_MEMBERS);

        let can = Moderation::of(&world, BOB, VOICE);

        assert!(can.mute.is_some());
        assert_eq!(can.deafen, None);
        assert!(can.can_disconnect);
        assert_eq!(can.targets, []);
    }

    #[test]
    fn nobody_moderates_themselves() {
        let world = world_with(Permissions::all());

        assert_eq!(Moderation::of(&world, ME, VOICE), Moderation::default());
        assert!(!can_move(&world, ME, VOICE));
    }

    #[test]
    fn a_volume_is_a_whole_percentage() {
        assert_eq!(percent(99.6), 100);
        assert_eq!(percent(-1.0), 0);
    }
}
