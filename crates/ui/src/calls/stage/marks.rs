//! How somebody in a call does, at the edge of their tile.

use dioxus::prelude::*;
use veyvox_call::{Receive, session::Session};
use veyvox_client::world::World;
use veyvox_protocol::VoiceRestriction;

use super::super::{Participant, around::is_for_the_absent, use_phone};
use crate::{account::Known, parts::shapes, texts::use_texts};

const MICROPHONE: &str =
    "M12 2C10.9 2 10 2.9 10 4V12C10 13.1 10.9 14 12 14C13.1 14 14 13.1 14 12V4C14 2.9 13.1 2 12 2Z";
const SPEAKER: &str = "M3 9v6h4l5 5V4L7 9H3z";
const CROSS: &str = "M3 3L21 21";

/// Who closed something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
    Themself,
    Others,
}

impl By {
    const fn class(self) -> &'static str {
        match self {
            Self::Themself => "bg-accent-rose/90",
            Self::Others => "bg-accent-amber/90",
        }
    }
}

/// The marks of a tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct Marks {
    muted: Option<By>,
    deafened: Option<By>,
    /// Whether somebody else shows a camera, and whether it is not received here.
    camera: Option<bool>,
    /// They are not heard here.
    is_silenced: bool,
}

impl Marks {
    pub(super) fn of(world: &World, session: &Session, person: Participant) -> Self {
        let place = session.room().and_then(|room| world.channel(room.id));
        let imposed = place.map_or_default(|(space, channel)| {
            let VoiceRestriction {
                permission_muted, ..
            } = world.calls().restriction(space.id(), person.id, channel.id);
            VoiceRestriction {
                permission_muted: permission_muted || is_for_the_absent(world, channel.id),
                ..world.calls().restriction(space.id(), person.id, channel.id)
            }
        });
        let by = |is_so: bool, is_imposed: bool| match (is_imposed, is_so) {
            (true, _) => Some(By::Others),
            (false, true) => Some(By::Themself),
            (false, false) => None,
        };
        let is_kept_silent =
            imposed.space_muted || imposed.space_deafened || imposed.permission_muted;
        let is_closed =
            session.is_camera_closed(person.id) || session.settings().receive == Receive::Audio;
        Self {
            muted: by(person.is_muted, is_kept_silent),
            deafened: by(person.is_deafened, imposed.space_deafened),
            camera: (!person.is_own && person.has_camera).then_some(is_closed),
            is_silenced: !person.is_own && session.is_silenced(person.id),
        }
    }

    pub(super) fn is_empty(self) -> bool {
        self == Self::default()
    }

    /// Whether they could be heard if they spoke.
    pub(super) const fn can_speak(self) -> bool {
        self.muted.is_none() && self.deafened.is_none()
    }
}

/// The marks of somebody, as they change.
pub(super) fn use_marks(person: Participant) -> Memo<Marks> {
    let phone = use_phone();
    let known: Known = use_context();
    use_memo(use_reactive!(|person| {
        let known = known.read();
        known
            .as_ref()
            .map_or_default(|world| Marks::of(world, &phone.session().read(), person))
    }))
}

#[component]
pub(super) fn MarkRow(marks: Marks) -> Element {
    let texts = use_texts();
    rsx! {
        if let Some(by) = marks.muted {
            Mark { class: by.class(), shapes: vec![MICROPHONE], lines: vec![CROSS] }
        }
        if let Some(by) = marks.deafened {
            Mark {
                class: by.class(),
                shapes: vec![shapes::HEADPHONES],
                lines: vec![CROSS],
            }
        }
        if let Some(is_closed) = marks.camera {
            Mark {
                class: "bg-tint/20",
                shapes: vec![shapes::CAMERA],
                lines: if is_closed { vec!["M1 1L23 23"] } else { vec![] },
            }
        }
        if marks.is_silenced {
            Mark {
                class: "bg-tint/20",
                title: texts.get("voice:badges.locallyMuted"),
                shapes: vec![SPEAKER],
                lines: vec!["M17 7L23 13", "M23 7L17 13"],
            }
        }
    }
}

#[component]
fn Mark(
    class: &'static str,
    #[props(default, into)] title: Option<String>,
    shapes: Vec<&'static str>,
    lines: Vec<&'static str>,
) -> Element {
    rsx! {
        div {
            class: "w-5 h-5 {class} rounded-full flex items-center justify-center",
            title,
            svg {
                width: "12",
                height: "12",
                view_box: "0 0 24 24",
                fill: "white",
                "aria-hidden": "true",
                for shape in shapes {
                    path { d: shape }
                }
                for line in lines {
                    path {
                        d: line,
                        stroke: "white",
                        stroke_width: "2",
                        stroke_linecap: "round",
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use veyvox_call::settings::CallSettings;
    use veyvox_client::world::fixtures::{BOB, ME, VOICE, world};

    use super::*;

    const fn person(is_own: bool) -> Participant {
        Participant {
            id: if is_own { ME } else { BOB },
            is_own,
            is_muted: false,
            is_deafened: false,
            has_camera: true,
            shares_screen: false,
        }
    }

    fn session() -> Session {
        let mut session = Session::new(CallSettings::default());
        session.join(VOICE, Duration::ZERO);
        session
    }

    #[test]
    fn whoever_a_moderator_muted_has_another_colour() {
        // The world of the tests has Bob muted by a moderator.
        let marks = Marks::of(&world(), &session(), person(false));

        assert_eq!(marks.muted, Some(By::Others));
        assert!(!marks.can_speak());
    }

    #[test]
    fn the_own_tile_says_nothing_of_the_own_camera() {
        let marks = Marks::of(&world(), &session(), person(true));

        assert_eq!(marks, Marks::default());
        assert!(marks.is_empty());
    }

    #[test]
    fn a_camera_that_is_not_received_is_crossed_out() {
        let mut session = session();
        assert_eq!(
            Marks::of(&world(), &session, person(false)).camera,
            Some(false)
        );

        session.close_camera_of(BOB, true, Duration::ZERO);
        assert_eq!(
            Marks::of(&world(), &session, person(false)).camera,
            Some(true)
        );
    }
}
