use std::time::Duration;

use dioxus::prelude::*;
use veyvox_call::{
    Receive,
    session::{Connection, Quality, Session},
};
use veyvox_client::time::sleep;
use veyvox_client::world::{World, spaces::JoinedSpace};
use veyvox_domain::{
    ids::{ConversationId, SpaceId, UserId},
    permissions::Permissions,
};
use veyvox_locale::Formats;
use veyvox_protocol::VoiceRestriction;

use super::{
    channels::{List, Listed, SettingsGear, ShownChannel, Target},
    conversations::ActiveMark,
    joining::use_joining,
};
use crate::{
    account::Known,
    calls::{Participant, can_move, participants, use_call, use_person_menu, use_phone},
    host::now_ms,
    layers::{Handle, Side, use_menu},
    parts::{Avatar, BotBadge, Crossed, Face, Icon, Silent, shapes},
    people::use_people,
    texts::use_texts,
    windows::{Window, use_windows},
};

/// A voice channel and the people in it.
#[component]
pub(super) fn VoiceChannel(list: List, channel: ShownChannel) -> Element {
    let texts = use_texts();
    let joining = use_joining();
    let phone = use_phone();
    let known: Known = use_context();
    let id = channel.id;
    let is_here = use_call(move |session| session.room().is_some_and(|room| room.id == id));
    let is_here = use_memo(use_reactive!(|is_here| is_here));
    let room = use_memo(move || {
        let known = known.read();
        let world = known.as_ref()?;
        // Everything in a call changes often, and only this channel shows it.
        if is_here() {
            ShownRoom::of(world, id, Some(&phone.session().read()))
        } else {
            ShownRoom::of(world, id, None)
        }
    });

    let can_enter = channel.permissions.contains(Permissions::CONNECT);
    let colors = if !can_enter {
        "text-txt-tertiary/50 cursor-not-allowed"
    } else if is_here() {
        "bg-surface-elevated text-txt-primary"
    } else {
        "text-txt-tertiary hover:text-txt-secondary hover:bg-interactive-hover"
    };
    let is_target = list.moving.target() == Some(Target::Call(id));
    rsx! {
        div { class: if is_target { "rounded-[8px] ring-1 ring-accent-mint/40" },
            button {
                class: "relative w-full flex items-center gap-1.5 px-[10px] h-8 rounded-[6px] group transition-colors {colors} touch:h-10",
                title: if can_enter { None } else { Some(texts.get("voice:connectLocked")) },
                onclick: move |_| {
                    if can_enter {
                        joining.click(id);
                    }
                },
                if is_here() && can_enter {
                    ActiveMark {}
                }
                Icon {
                    shape: if can_enter { shapes::VOICE } else { shapes::LOCK },
                    size: 18,
                    class: if can_enter { "flex-shrink-0 text-txt-tertiary" } else { "flex-shrink-0 text-txt-tertiary/50" },
                }
                span { class: "truncate text-[15px] font-medium flex-1 text-left", {channel.name} }
                if channel.has_settings {
                    SettingsGear { space: channel.space_id, channel: id }
                }
                if let Some(room) = &*room.read() {
                    Timer { since_ms: room.since_ms }
                }
            }
            if let Some(room) = room() {
                div { class: "ml-9 mt-0.5 space-y-0.5",
                    for guest in room.people {
                        GuestRow {
                            key: "{guest.face.id}",
                            list,
                            space: channel.space_id,
                            channel: id,
                            guest,
                        }
                    }
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct ShownRoom {
    since_ms: i64,
    people: Vec<Guest>,
}

impl ShownRoom {
    /// The people in a channel, `None` if nobody is. In the call of this client it is known
    /// better how they are.
    fn of(world: &World, id: ConversationId, session: Option<&Session>) -> Option<Self> {
        let (space, _) = world.channel(id)?;
        let room = world.calls().room(id)?;
        let known_better = session.map(|session| participants(session, world));
        let known_better = known_better.unwrap_or_default();
        let guest = |user: &UserId| {
            let mut guest = Guest::of(world, space, id, *user);
            let better = known_better.iter().find(|it| it.id == *user);
            if let (Some(better), Some(session)) = (better, session) {
                guest.see(*better, session);
            }
            guest
        };
        Some(Self {
            since_ms: room.since_ms,
            people: room.people.iter().map(guest).collect(),
        })
    }
}

/// Somebody in a call.
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a sign of its own next to a name, and any of them can be there"
)]
pub(crate) struct Guest {
    face: Face,
    is_own: bool,
    is_bot: bool,
    is_muted: bool,
    is_deafened: bool,
    has_camera: bool,
    /// Their camera is not received here.
    is_camera_closed: bool,
    shares_screen: bool,
    /// They are not heard here.
    is_silenced: bool,
    game: Option<String>,
    restriction: VoiceRestriction,
    /// Whether this is the call of this client, which hears them speak.
    is_here: bool,
    /// What is wrong with their connection.
    trouble: Option<&'static str>,
    can_move: bool,
}

impl Guest {
    fn of(world: &World, space: &JoinedSpace, id: ConversationId, user_id: UserId) -> Self {
        let status = world.calls().status(user_id);
        let face = Face::of(world, [user_id]).pop();
        let mut restriction = world.calls().restriction(space.space.id, user_id, id);
        // Nobody speaks where people are moved who went away.
        restriction.permission_muted |= space.space.afk_channel_id == Some(id);
        Self {
            face: face.unwrap_or_else(|| Face {
                id: user_id,
                name: user_id.to_string(),
                picture: None,
                color: None,
            }),
            is_own: user_id == world.me().id,
            is_bot: world.person(user_id).is_some_and(|person| person.is_bot),
            is_muted: status.is_some_and(|it| it.is_muted),
            is_deafened: status.is_some_and(|it| it.is_deafened),
            has_camera: status.is_some_and(|it| it.is_camera_on),
            is_camera_closed: false,
            shares_screen: status.is_some_and(|it| it.is_screen_sharing),
            is_silenced: false,
            game: status.and_then(|it| Some(it.game.as_ref()?.name.clone())),
            restriction,
            is_here: false,
            trouble: None,
            can_move: can_move(world, user_id, id),
        }
    }

    /// Takes what the call itself says of them.
    fn see(&mut self, seen: Participant, session: &Session) {
        self.is_here = true;
        self.is_muted = seen.is_muted;
        self.is_deafened = seen.is_deafened;
        self.has_camera = seen.has_camera;
        self.shares_screen = seen.shares_screen;
        if seen.is_own {
            self.trouble = if session.connection() == Connection::Reconnecting {
                Some("voice:voiceDiagnostics.reconnecting")
            } else {
                matches!(session.quality(), Quality::Poor | Quality::Lost)
                    .then_some("voice:voiceDiagnostics.selfNetwork")
            };
        } else {
            self.is_camera_closed =
                session.is_camera_closed(seen.id) || session.settings().receive == Receive::Audio;
            self.is_silenced = session.is_silenced(seen.id);
        }
    }

    /// Whether this client would hear them, if they spoke.
    const fn can_be_heard(&self) -> bool {
        self.is_here && self.silenced().is_none() && !self.is_muted && !self.is_deafened
    }

    /// Why somebody else silenced them, if they did.
    const fn silenced(&self) -> Option<&'static str> {
        if self.restriction.permission_muted {
            Some("voice:badges.mutedNoPermission")
        } else if self.restriction.space_muted {
            Some("voice:badges.spaceMuted")
        } else if self.restriction.space_deafened {
            Some("voice:badges.mutedSpaceDeafened")
        } else {
            None
        }
    }
}

const MICROPHONE: [&str; 2] = [shapes::MICROPHONE, shapes::MICROPHONE_STAND];
const WARNING: &str = "M12 2 1 21h22L12 2Zm1 16h-2v-2h2v2Zm0-4h-2v-4h2v4Z";

/// Their picture, with a ring while they speak.
#[component]
fn GuestPicture(face: Face, is_own: bool, can_speak: bool) -> Element {
    let id = face.id;
    let is_speaking =
        use_call(move |session| session.speaks(id) || is_own && session.is_speaking());
    let ring = if is_speaking && can_speak {
        "rounded-full ring-2 ring-status-online"
    } else {
        ""
    };
    rsx! {
        div { class: "flex flex-shrink-0 {ring}",
            Avatar {
                picture: face.picture,
                name: face.name,
                id: face.id.to_string(),
                color: face.color,
                size: 24,
            }
        }
    }
}

#[component]
fn GuestRow(list: List, space: SpaceId, channel: ConversationId, guest: Guest) -> Element {
    let people = use_people();
    let menu = use_menu();
    let person_menu = use_person_menu();
    let mut element = use_signal(|| None::<Handle>);
    let user = guest.face.id;
    let row = Listed::Person(user, channel);
    let can_move = guest.can_move;
    let can_speak = guest.can_be_heard();
    let cursor = if can_move {
        "cursor-grab"
    } else {
        "cursor-pointer"
    };
    rsx! {
        div {
            role: "button",
            class: "px-[10px] py-1 rounded-[6px] hover:bg-interactive-hover transition-colors {cursor}",
            class: if list.moving.is_held(row) { "opacity-50" },
            onmounted: move |event| element.set(Some(Handle(event.data()))),
            onmousedown: move |event| {
                if can_move {
                    list.moving.press(row, &event);
                }
            },
            onclick: move |_| {
                people.show_next_to(user, Some(space), element.peek().clone(), Side::Right);
            },
            oncontextmenu: move |event| {
                event.stop_propagation();
                menu.open(&event, person_menu.items(user, channel));
            },
            div { class: "flex items-center gap-2",
                GuestPicture { face: guest.face.clone(), is_own: guest.is_own, can_speak }
                span { class: "flex items-center gap-1.5 flex-1 min-w-0",
                    span { class: "text-[13px] text-txt-secondary truncate min-w-0", {guest.face.name.clone()} }
                    if guest.is_bot {
                        BotBadge {}
                    }
                }
                Signs { guest }
            }
        }
    }
}

/// What there is to know about somebody next to their name.
#[component]
fn Signs(guest: Guest) -> Element {
    let texts = use_texts();
    let silenced = guest.silenced();
    let is_kept_deaf = guest.restriction.space_deafened;
    let trouble = guest
        .trouble
        .map(|key| texts.fill(key, &[("name", &guest.face.name)]));
    rsx! {
        div { class: "flex items-center gap-1 flex-shrink-0",
            if let Some(trouble) = trouble {
                span {
                    class: "w-4 h-4 rounded-full bg-status-idle/15 text-status-idle flex items-center justify-center",
                    title: trouble,
                    Icon { shape: WARNING, size: 11 }
                }
            }
            if let Some(why) = silenced {
                span { class: "text-accent-amber", title: texts.get(why),
                    Crossed { shapes: MICROPHONE.to_vec(), size: 14 }
                }
            }
            if is_kept_deaf {
                span {
                    class: "text-accent-amber",
                    title: texts.get("voice:badges.spaceDeafened"),
                    Crossed { shapes: vec![shapes::HEADPHONES], size: 14 }
                }
            }
            if silenced.is_none() && guest.is_muted {
                span { class: "text-txt-danger", Crossed { shapes: MICROPHONE.to_vec(), size: 14 } }
            }
            if !is_kept_deaf && guest.is_deafened {
                span { class: "text-txt-danger",
                    Crossed { shapes: vec![shapes::HEADPHONES], size: 14 }
                }
            }
            if guest.has_camera {
                span { class: "text-txt-tertiary",
                    Crossed {
                        shapes: vec![shapes::CAMERA],
                        is_off: guest.is_camera_closed,
                        size: 14,
                    }
                }
            }
            if let Some(game) = guest.game {
                span {
                    role: "img",
                    class: "bg-accent-primary text-white px-1 h-[14px] rounded flex items-center",
                    title: texts.fill("voice:badges.inGame", &[("game", &game)]),
                    Icon { shape: shapes::GAMEPAD, size: 12 }
                }
            }
            if guest.shares_screen {
                span { class: "bg-accent-rose text-white text-[9px] font-bold px-1 rounded leading-[14px]",
                    {texts.get("voice:badges.live")}
                }
            }
            if guest.is_silenced {
                span { class: "text-txt-tertiary", title: texts.get("voice:badges.locallyMuted"),
                    Silent { size: 14 }
                }
            }
        }
    }
}

/// The people in a voice channel, on a phone. A tap shows who they are.
#[component]
pub(crate) fn GuestsOf(space: SpaceId, channel: ConversationId) -> Element {
    let people = use_guests(channel);
    rsx! {
        if !people.read().is_empty() {
            div { class: "ml-7 mt-0.5 space-y-0.5",
                for guest in people() {
                    PocketGuest { key: "{guest.face.id}", space, channel, guest }
                }
            }
        }
    }
}

/// The people in a voice channel, as this client knows them best.
pub(crate) fn use_guests(channel: ConversationId) -> Memo<Vec<Guest>> {
    let phone = use_phone();
    let known: Known = use_context();
    let is_here = use_call(move |session| session.room().is_some_and(|room| room.id == channel));
    let is_here = use_memo(use_reactive!(|is_here| is_here));
    use_memo(use_reactive!(|channel| {
        let known = known.read();
        let Some(world) = known.as_ref() else {
            return Vec::new();
        };
        // Everything in a call changes often, and only whoever shows it is drawn again.
        let room = if is_here() {
            ShownRoom::of(world, channel, Some(&phone.session().read()))
        } else {
            ShownRoom::of(world, channel, None)
        };
        room.map_or_default(|room| room.people)
    }))
}

/// Them one below the other, to look at.
#[component]
pub(crate) fn GuestList(guests: Memo<Vec<Guest>>) -> Element {
    rsx! {
        div { class: "space-y-1",
            for guest in guests() {
                div {
                    key: "{guest.face.id}",
                    class: "py-1.5 rounded-lg flex items-center gap-2",
                    GuestPicture {
                        face: guest.face.clone(),
                        is_own: guest.is_own,
                        can_speak: guest.can_be_heard(),
                    }
                    span { class: "flex items-center gap-1.5 flex-1 min-w-0",
                        span { class: "text-[13px] text-txt-secondary truncate min-w-0", {guest.face.name.clone()} }
                        if guest.is_bot {
                            BotBadge {}
                        }
                    }
                    Signs { guest }
                }
            }
        }
    }
}

#[component]
fn PocketGuest(space: SpaceId, channel: ConversationId, guest: Guest) -> Element {
    let menu = use_menu();
    let person_menu = use_person_menu();
    let windows = use_windows();
    let user = guest.face.id;
    rsx! {
        div {
            class: "px-3 py-1 rounded-lg hover:bg-interactive-hover transition-colors flex items-center gap-2",
            onclick: move |_| windows.open(Window::Profile(user, Some(space))),
            oncontextmenu: move |event| {
                event.stop_propagation();
                menu.open(&event, person_menu.items(user, channel));
            },
            GuestPicture {
                face: guest.face.clone(),
                is_own: guest.is_own,
                can_speak: guest.can_be_heard(),
            }
            span { class: "flex items-center gap-1.5 flex-1 min-w-0",
                span { class: "text-xs text-txt-secondary truncate min-w-0", {guest.face.name.clone()} }
                if guest.is_bot {
                    BotBadge {}
                }
            }
            Signs { guest }
        }
    }
}

/// How long the call has been going on.
#[component]
fn Timer(since_ms: i64) -> Element {
    let texts = use_texts();
    let seconds = move || (now_ms() - since_ms).max(0) / 1000;
    let mut elapsed = use_signal(seconds);
    use_effect(use_reactive!(|since_ms| {
        elapsed.set((now_ms() - since_ms).max(0) / 1000);
    }));
    use_future(move || async move {
        loop {
            sleep(Duration::from_secs(1)).await;
            elapsed.set(seconds());
        }
    });

    let duration = Formats::duration(elapsed().unsigned_abs());
    rsx! {
        span {
            class: "flex flex-shrink-0 items-center gap-1 text-[11px] leading-none tabular-nums text-txt-tertiary",
            title: texts.fill("voice:channelDuration", &[("duration", &duration)]),
            "aria-hidden": "true",
            svg {
                width: "12",
                height: "12",
                view_box: "0 0 24 24",
                fill: "none",
                stroke: "currentColor",
                stroke_width: "2",
                circle { cx: "12", cy: "12", r: "9" }
                path { d: "M12 7v5l3 2" }
            }
            {duration.clone()}
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use veyvox_call::settings::CallSettings;
    use veyvox_client::world::fixtures::{BOB, VOICE, hear, world};

    use super::*;

    fn bob(world: &World, session: Option<&Session>) -> Guest {
        let room = ShownRoom::of(world, VOICE, session).unwrap();
        room.people
            .into_iter()
            .find(|it| it.face.id == BOB)
            .unwrap()
    }

    #[test]
    fn a_channel_nobody_is_in_shows_nobody() {
        let mut world = world();
        hear(
            &mut world,
            json!({ "type": "voice_state_update", "channelId": VOICE, "userId": BOB, "action": "leave" }),
        );

        assert_eq!(ShownRoom::of(&world, VOICE, None), None);
    }

    #[test]
    fn people_elsewhere_are_shown_as_the_server_says() {
        let bob = bob(&world(), None);

        assert!(bob.has_camera);
        assert!(!bob.is_here);
        assert_eq!(bob.silenced(), Some("voice:badges.spaceMuted"));
    }

    #[test]
    fn in_the_own_call_it_counts_what_arrives() {
        let mut session = Session::new(CallSettings::default());
        session.join(VOICE, Duration::ZERO);
        session.silence(BOB, true);

        let bob = bob(&world(), Some(&session));

        assert!(bob.is_here);
        assert!(!bob.has_camera, "nothing of it arrives");
        assert!(bob.is_silenced);
    }
}
