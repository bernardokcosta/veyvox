//! The sounds of spaces in this client: what is known of them, and which one plays.

use std::{collections::BTreeMap, time::Duration};

use dioxus::prelude::*;
use veyvox_call::{
    engine::Clip as Played,
    session::{Connection, Session},
};
use veyvox_client::time::sleep;
use veyvox_client::{
    api::{Answer, Api, Failure},
    world::World,
};
use veyvox_domain::{
    ids::{ConversationId, ItemId, SpaceId},
    permissions::Permissions,
};
use veyvox_protocol::{
    ServerEvent,
    soundboard::{MAX_SOUND_SECONDS, Sound, Soundboard, SoundboardSettings},
};

use super::kept::{Kept, Shortcut};
use crate::{
    account::{Account, Known},
    calls::{Phone, is_for_the_absent},
    desk::Desk,
    host::Host,
    own::Own,
    parts::Toasts,
    settings::Settings,
    texts::Texts,
};

/// What is kept for this account.
const NAME: &str = "soundboard";
/// The server takes one sound in this time from everybody.
const REST: Duration = Duration::from_secs(2);
const LONGEST_REST: Duration = Duration::from_secs(60);

/// What is known of the sounds of a space.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Entry {
    pub(super) board: Option<Soundboard>,
    /// Why there are none.
    pub(super) problem: Option<String>,
    /// The question whose answer counts.
    turn: u32,
}

/// The one sound that plays here, whoever began it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Playing {
    sound: ItemId,
    /// The number the engine knows it by, once it was loaded.
    id: Option<u32>,
}

/// A voice channel and its space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Hall {
    pub(crate) space: SpaceId,
    pub(crate) channel: ConversationId,
}

#[derive(Clone, Copy)]
pub(crate) struct Board {
    entries: Signal<BTreeMap<SpaceId, Entry>>,
    kept: Signal<Kept>,
    playing: Signal<Option<Playing>>,
    /// Whether a sound was sent off and nobody can play another one yet.
    is_resting: Signal<bool>,
    /// Whether the small panel with the sounds is open.
    is_open: Signal<bool>,
    /// Counts what was to be played, so that a file that comes late plays nothing.
    turn: CopyValue<u32>,
    own: CopyValue<Option<Own>>,
    host: CopyValue<std::rc::Rc<dyn Host>>,
    account: Account,
    known: Known,
    phone: Phone,
    desk: Desk,
    settings: Signal<Settings>,
    toasts: Toasts,
    texts: Texts,
}

impl PartialEq for Board {
    fn eq(&self, other: &Self) -> bool {
        self.entries == other.entries
    }
}

/// Makes the sounds for everything below.
pub(crate) fn use_board_provider(phone: &Phone, desk: Desk) -> Board {
    let phone = *phone;
    let board = use_context_provider(|| Board {
        entries: Signal::new(BTreeMap::new()),
        kept: Signal::new(Kept::default()),
        playing: Signal::new(None),
        is_resting: Signal::new(false),
        is_open: Signal::new(false),
        turn: CopyValue::new(0),
        own: CopyValue::new(None),
        host: CopyValue::new(consume_context()),
        account: consume_context(),
        known: consume_context(),
        phone,
        desk,
        settings: consume_context(),
        toasts: consume_context(),
        texts: consume_context(),
    });
    // Another call, or none any more: nothing of the last one plays on.
    let heard = use_memo(move || board.heard_in());
    use_effect(move || {
        let hall = heard();
        board.stop();
        if let Some(hall) = hall {
            board.load(hall.space);
        }
    });
    use_effect(move || {
        let over = *phone.played().read();
        let now = *board.playing.peek();
        if let (Some(over), Some(playing)) = (over, now)
            && playing.id == Some(over.id)
        {
            board.over(over.was_heard);
        }
    });
    let volume = use_memo(move || board.volume());
    use_effect(move || {
        let volume = volume();
        if let Some(Playing { id: Some(id), .. }) = *board.playing.peek() {
            phone.play_at(id, volume);
        }
    });
    board
}

pub(crate) fn use_board() -> Board {
    use_context()
}

/// Whether [`Board::told`] wants to hear it.
pub(crate) const fn is_about_sounds(event: &ServerEvent) -> bool {
    matches!(
        event,
        ServerEvent::Ready(_)
            | ServerEvent::SoundboardUpdated { .. }
            | ServerEvent::SoundboardPlay { .. }
    )
}

impl Board {
    /// Goes on with what this account chose on this device.
    pub(crate) fn restore(mut self, own: Own) {
        self.kept.set(own.load(NAME).unwrap_or_default());
        self.own.set(Some(own));
    }

    /// Whether the small panel with the sounds is open.
    pub(crate) fn is_open(self) -> bool {
        (self.is_open)()
    }

    pub(super) fn set_open(mut self, is_open: bool) {
        if *self.is_open.peek() != is_open {
            self.is_open.set(is_open);
        }
    }

    /// What this account chose.
    pub(super) const fn kept(self) -> Signal<Kept> {
        self.kept
    }

    pub(super) fn keep(mut self, change: impl FnOnce(&mut Kept)) {
        change(&mut self.kept.write());
        if let Some(own) = &*self.own.peek() {
            own.save(NAME, &*self.kept.peek());
        }
    }

    pub(crate) fn api(self) -> Option<Api> {
        self.account.peek().clone()
    }

    // --- What there is ---

    /// What is known of the sounds of a space.
    pub(super) fn entry(self, space: SpaceId) -> Entry {
        self.entries.read().get(&space).cloned().unwrap_or_default()
    }

    /// What a space allows, once that is known.
    pub(crate) fn settings_of(self, space: SpaceId) -> Option<SoundboardSettings> {
        let entries = self.entries.read();
        Some(entries.get(&space)?.board.as_ref()?.settings)
    }

    /// A space allows something else now.
    pub(crate) fn has_settings(mut self, space: SpaceId, settings: SoundboardSettings) {
        let mut entries = self.entries.write();
        if let Some(board) = entries.get_mut(&space).and_then(|it| it.board.as_mut()) {
            board.settings = settings;
        }
    }

    /// Asks for the sounds of a space. Those that are known stay until the answer is there.
    pub(super) fn load(mut self, space: SpaceId) {
        let Some(api) = self.api() else {
            return;
        };
        let turn = {
            let mut entries = self.entries.write();
            let entry = entries.entry(space).or_default();
            entry.turn += 1;
            entry.problem = None;
            entry.turn
        };
        self.desk.spawn(async move {
            let answer = api.soundboard(space).await;
            let mut entries = self.entries.write();
            let Some(entry) = entries.get_mut(&space).filter(|entry| entry.turn == turn) else {
                return;
            };
            match answer {
                Ok(mut board) => {
                    let settings = &mut board.settings;
                    settings.max_duration_seconds =
                        settings.max_duration_seconds.min(MAX_SOUND_SECONDS);
                    entry.board = Some(board);
                }
                // Whoever lost the right to see them does not go on with old ones.
                Err(failure) => {
                    entry.board = None;
                    entry.problem = Some(self.texts.failure(&failure));
                }
            }
        });
    }

    // --- What plays ---

    /// The voice channel of the call, if this client hears it.
    fn heard_in(self) -> Option<Hall> {
        let channel = hears(&self.phone.session().read())?;
        let known = self.known.read();
        let (space, _) = known.as_ref()?.channel(channel)?;
        Some(Hall {
            space: space.space.id,
            channel,
        })
    }

    /// The same, if this account may play sounds there. Whoever turned off their own
    /// microphone still can.
    pub(crate) fn plays_in(self) -> Option<Hall> {
        let hall = self.heard_in()?;
        let is_silenced = self.phone.session().read().imposed().is_muted;
        let known = self.known.read();
        (!is_silenced && may_play(known.as_ref()?, hall.channel)).then_some(hall)
    }

    /// Whether this sound plays here at the moment.
    pub(super) fn plays(self, sound: ItemId) -> bool {
        self.playing.read().is_some_and(|it| it.sound == sound)
    }

    pub(super) fn is_playing(self) -> bool {
        self.playing.read().is_some()
    }

    /// Whether the next sound has to wait.
    pub(super) fn is_resting(self) -> bool {
        *self.is_resting.read()
    }

    /// As loud as somebody chose for sounds, and for the call.
    fn volume(self) -> u16 {
        let of_call = self.phone.session().read().settings().output_volume;
        let volume = u32::from(self.kept.read().volume()) * u32::from(of_call) / 100;
        u16::try_from(volume).unwrap_or(u16::MAX)
    }

    /// Plays a sound for everybody in the call. `refused` hears why the server did not.
    pub(super) fn play(mut self, hall: Hall, sound: &Sound, refused: Callback<String>) {
        let is_allowed = {
            let entries = self.entries.peek();
            let board = entries.get(&hall.space).and_then(|it| it.board.as_ref());
            board.is_some_and(|board| {
                board.settings.enabled
                    && sound.duration_seconds <= board.settings.max_duration_seconds
            })
        };
        if !is_allowed || *self.is_resting.peek() || self.plays_in() != Some(hall) {
            return;
        }
        let Some(api) = self.api() else {
            return;
        };
        self.is_resting.set(true);
        let id = sound.id;
        self.desk.spawn(async move {
            let answer = api.play_sound(hall.space, id, hall.channel).await;
            if let Err(failure) = &answer {
                refused.call(self.texts.failure(failure));
            }
            sleep(rest_after(&answer)).await;
            self.is_resting.set(false);
        });
    }

    /// Plays a sound here only, in place of the one that plays.
    pub(super) fn hear(mut self, hall: Hall, sound: Sound) {
        if self.heard_in() != Some(hall) {
            return;
        }
        self.stop();
        self.playing.set(Some(Playing {
            sound: sound.id,
            id: None,
        }));
        let turn = *self.turn.peek();
        let host = self.host.peek().clone();
        let api = self.api();
        let own = self.own.peek().clone();
        self.desk.spawn(async move {
            // A sound never changes: only its name does.
            let name =
                own.map_or_else(String::new, |own| own.named(&format!("sound-{}", sound.id)));
            let mut file = host.kept_sound(&name).await;
            if file.is_none()
                && let Some(api) = api
                && let Ok(bytes) = api.sound_file(&sound).await
            {
                file = host.keep_sound(&name, bytes).await;
            }
            if *self.turn.peek() != turn {
                return;
            }
            let Some(file) = file else {
                self.over(false);
                return;
            };
            let volume = self.volume();
            let id = self.phone.play(Played::File(file), volume);
            self.playing.set(Some(Playing {
                sound: sound.id,
                id: Some(id),
            }));
        });
    }

    /// Ends the sound that plays, here only.
    pub(super) fn stop(mut self) {
        self.turn += 1;
        if let Some(Playing { id: Some(id), .. }) = self.playing.take() {
            self.phone.hush(id);
        }
    }

    fn over(mut self, was_heard: bool) {
        self.turn += 1;
        self.playing.set(None);
        if !was_heard {
            self.toasts
                .warn(self.texts.get("voice:soundboard.playFailed"));
        }
    }

    // --- What happens ---

    /// The server said something about sounds.
    pub(crate) fn told(self, event: ServerEvent) {
        match event {
            ServerEvent::SoundboardPlay {
                channel_id: channel,
                space_id: space,
                sound,
            } => self.hear(Hall { space, channel }, sound),
            ServerEvent::SoundboardUpdated { space_id } => {
                if self.entries.peek().contains_key(&space_id) {
                    self.load(space_id);
                }
            }
            // What happened without a connection is not told again.
            ServerEvent::Ready(_) => {
                let known: Vec<SpaceId> = self.entries.peek().keys().copied().collect();
                for space in known {
                    self.load(space);
                }
            }
            _ => {}
        }
    }

    /// Whether keys already do something else: play another sound, or something in a call.
    pub(super) fn is_taken(self, space: SpaceId, sound: ItemId, shortcut: &Shortcut) -> bool {
        let entries = self.entries.peek();
        let board = entries.get(&space).and_then(|entry| entry.board.as_ref());
        let kept = self.kept.peek();
        let is_for_another = board.is_some_and(|board| {
            board
                .sounds
                .iter()
                .any(|other| other.id != sound && kept.shortcut(space, other.id) == Some(shortcut))
        });
        is_for_another || shortcut.is_for_calls(&self.settings.peek().keybinds)
    }

    /// Keys were pressed, and nobody writes. Says whether a sound plays because of them.
    pub(crate) fn press(self, event: &KeyboardEvent) -> bool {
        if event.is_auto_repeating() {
            return false;
        }
        let Some(shortcut) = Shortcut::of(event) else {
            return false;
        };
        if shortcut.is_for_calls(&self.settings.peek().keybinds) {
            return false;
        }
        let Some(hall) = self.plays_in() else {
            return false;
        };
        let sound = {
            let entries = self.entries.peek();
            let board = entries.get(&hall.space).and_then(|it| it.board.as_ref());
            let kept = self.kept.peek();
            board.and_then(|board| {
                let mut sounds = board.sounds.iter();
                sounds
                    .find(|sound| kept.shortcut(hall.space, sound.id) == Some(&shortcut))
                    .cloned()
            })
        };
        let Some(sound) = sound else {
            return false;
        };
        let toasts = self.toasts;
        self.play(hall, &sound, Callback::new(move |why| toasts.warn(why)));
        true
    }
}

/// The voice channel in which others are heard.
fn hears(session: &Session) -> Option<ConversationId> {
    let room = session.room().filter(|room| !room.is_direct)?;
    let is_heard = session.connection() == Connection::Connected
        && !session.is_deafened()
        && !session.imposed().is_deafened;
    is_heard.then_some(room.id)
}

fn may_play(world: &World, channel: ConversationId) -> bool {
    let Some((space, there)) = world.channel(channel) else {
        return false;
    };
    let rights = there.my_permissions.unwrap_or(space.my_permissions);
    let needed = Permissions::VIEW_CHANNEL | Permissions::CONNECT | Permissions::SPEAK;
    rights.contains(needed) && !is_for_the_absent(world, channel)
}

/// How long the server takes no other sound.
fn rest_after(answer: &Answer<()>) -> Duration {
    match answer {
        Ok(()) => REST,
        Err(Failure::Refused(refusal)) => refusal.retry_after.map_or(Duration::ZERO, |wait| {
            Duration::from_secs(wait.max(1)).min(LONGEST_REST)
        }),
        Err(_) => Duration::ZERO,
    }
}
