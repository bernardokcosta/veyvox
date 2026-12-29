//! The games of the call: which there are, the one that is played, and its page. It lasts
//! while somebody is elsewhere in the app, so that a match goes on.

use std::{
    collections::{BTreeMap, VecDeque},
    time::Duration,
};

use dioxus::prelude::*;
use serde_json::Value;
use veyvox_call::session::{Connection, Room};
use veyvox_client::{
    api::{Api, Failure, RoomPath},
    time::sleep,
    world::World,
};
use veyvox_domain::ids::{ConversationId, SpaceId};
use veyvox_pages::{
    engine::{
        self, Audio, Endpoint, Fact, GamePage, Obstacle, PageOrder, PageSource, Player, Question,
        Refusal, Visibility, Wish,
    },
    realtime::{NoAdmission, People, Person},
};
use veyvox_protocol::{
    ErrorCode, ServerEvent, VoiceGame,
    games::{AvailableGame, GameRoom},
};

use super::{Seat, screen::Presenting};
use crate::{
    account::Known,
    app::use_tastes,
    calls::{CallKeys, Look, Phone, RoomKey, effect_volume, participants, use_look},
    desk::Desk,
    host::{now_ms, use_host},
    keys::{KeyAction, Keybind},
    layers::{Layers, use_layers},
    own::Own,
    pages::{Library, Page, use_page},
    parts::Tone,
    settings::{Settings, use_settings},
    soundboard::use_board,
    system::Tastes,
    watched::use_watched,
};

/// How often the rooms are looked at again, whatever the server says.
const REFRESH: Duration = Duration::from_secs(30);
/// How long a game stays open while the call comes back by itself.
const PATIENCE: Duration = Duration::from_secs(60);
/// The server lists rooms only for whoever has a seat in the call, and a question can
/// overtake the one that gives them one.
const RETRY: Duration = Duration::from_millis(500);
const ATTEMPTS: usize = 6;
/// What comes before the name of what the client before this one kept.
const ADOPTED: &str = "adopted-";
/// A game that broke after this long is opened again without a word. One that breaks at once
/// would do so for ever.
const LIVED_MS: i64 = 60_000;

/// A voice channel where games can be played, and its space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Table {
    space: SpaceId,
    channel: ConversationId,
}

/// The call, as far as games care.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Reach {
    table: Option<Table>,
    connection: Connection,
}

impl Reach {
    fn of(world: &World, room: Option<Room>, connection: Connection) -> Self {
        let room = room.filter(|room| !room.is_direct && world.supports_games());
        let table = room.and_then(|room| {
            let (space, _) = world.channel(room.id)?;
            Some(Table {
                space: space.id(),
                channel: room.id,
            })
        });
        Self { table, connection }
    }

    /// Where games can be played right now.
    fn connected(self) -> Option<Table> {
        self.table
            .filter(|_| self.connection == Connection::Connected)
    }

    /// Whether a game stays open.
    fn holds(self, is_late: bool) -> bool {
        self.table.is_some()
            && match self.connection {
                Connection::Connected => true,
                Connection::Connecting | Connection::Reconnecting => !is_late,
                Connection::None => false,
            }
    }
}

/// A room that somebody wants to be in as soon as they are in its call.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Wanted {
    channel: ConversationId,
    game: String,
    room: String,
}

/// Everything about games that outlives a screen.
#[derive(Clone, Copy)]
pub(crate) struct Arcade {
    reach: Memo<Reach>,
    games: Signal<Vec<AvailableGame>>,
    rooms: Signal<Vec<GameRoom>>,
    seat: Signal<Option<Seat>>,
    /// Whether the game is large, and not one tile among others.
    is_focused: Signal<bool>,
    /// How many places show the game at the moment.
    stages: Signal<u32>,
    wanted: Signal<Option<Wanted>>,
    /// The questions whose answers count.
    turns: CopyValue<(u32, u32)>,
    pub(super) page: Page,
    pub(super) presenting: Presenting,
    /// Whether the game hands on the keys that it does not need. Only asked where the app
    /// does not hear them itself.
    passes_keys: Signal<bool>,
    call_keys: CallKeys,
    /// Since when the page is there, and which of the seat it is.
    opened_ms: CopyValue<i64>,
    stored: CopyValue<Stored>,
    /// Whether somebody was told that the game wants the key they speak with.
    has_warned: CopyValue<bool>,
    pub(super) library: CopyValue<Library>,
    known: Known,
    phone: Phone,
    desk: Desk,
    settings: Signal<Settings>,
    tastes: ReadSignal<Tastes>,
}

/// What the game that is open keeps on this device.
#[derive(Default)]
struct Stored {
    own: Option<Own>,
    name: String,
    values: BTreeMap<String, String>,
}

impl PartialEq for Arcade {
    fn eq(&self, other: &Self) -> bool {
        self.seat == other.seat
    }
}

pub(crate) fn use_arcade() -> Arcade {
    use_context()
}

/// Whether [`Arcade::told`] wants to hear it.
pub(crate) const fn is_about_games(event: &ServerEvent) -> bool {
    matches!(event, ServerEvent::GameUpdated { .. })
}

/// Makes the games for everything below.
pub(crate) fn use_arcade_provider(phone: &Phone, known: Known, desk: Desk) -> Arcade {
    let phone = *phone;
    let settings = use_settings();
    let tastes = use_tastes();
    let library: Library = use_context();
    let call_keys: CallKeys = use_context();
    let mut wishes = use_signal(VecDeque::<Wish>::new);
    let page = use_page(move |wish| wishes.write().push_back(wish));
    let reach = use_memo(move || {
        let session = phone.session();
        let session = session.read();
        let known = known.read();
        known.as_ref().map_or_else(Reach::default, |world| {
            Reach::of(world, session.room(), session.connection())
        })
    });
    let arcade = use_context_provider(|| Arcade {
        reach,
        games: Signal::new(Vec::new()),
        rooms: Signal::new(Vec::new()),
        seat: Signal::new(None),
        is_focused: Signal::new(false),
        stages: Signal::new(0),
        wanted: Signal::new(None),
        turns: CopyValue::new((0, 0)),
        page,
        presenting: Presenting::new(&library),
        passes_keys: Signal::new(false),
        call_keys,
        opened_ms: CopyValue::new(0),
        stored: CopyValue::new(Stored::default()),
        has_warned: CopyValue::new(false),
        library: CopyValue::new(library),
        known,
        phone,
        desk,
        settings,
        tastes,
    });
    // Outside of the callback, where a change of what is read would be forbidden.
    // Games and players are heard where calls are.
    let speakers = use_memo(move || phone.session().read().settings().speakers.clone());
    use_effect(move || arcade.library.peek().set_speakers(speakers()));
    use_effect(move || {
        if wishes.read().is_empty() {
            return;
        }
        let waiting = std::mem::take(&mut *wishes.write());
        for wish in waiting {
            arcade.grant(wish);
        }
    });
    arcade.use_lists();
    arcade.use_match();
    arcade.use_facts();
    arcade.use_screen();
    arcade
}

impl Arcade {
    /// Goes on with what this account has on this device.
    pub(crate) fn restore(mut self, own: Own) {
        self.stored.write().own = Some(own);
    }

    // --- What there is ---

    /// The voice channel of the call, if games can be played there.
    pub(crate) fn channel(self) -> Option<ConversationId> {
        self.reach.read().table.map(|table| table.channel)
    }

    /// Whether a game can be begun now.
    pub(crate) fn is_connected(self) -> bool {
        self.reach.read().connected().is_some()
    }

    pub(super) const fn games(self) -> Signal<Vec<AvailableGame>> {
        self.games
    }

    pub(crate) fn game(self, id: &str) -> Option<AvailableGame> {
        self.games.read().iter().find(|game| game.id == id).cloned()
    }

    pub(crate) const fn rooms(self) -> Signal<Vec<GameRoom>> {
        self.rooms
    }

    /// Where this client plays.
    pub(crate) const fn seat(self) -> Signal<Option<Seat>> {
        self.seat
    }

    /// Whether the game is the large tile of the call.
    pub(crate) fn is_large(self) -> bool {
        self.seat.read().is_some() && (self.is_focused)()
    }

    /// The room of the game that is the large tile.
    pub(crate) fn large_room(self) -> Option<RoomKey> {
        let seat = self.seat.read();
        let seat = seat.as_ref().filter(|_| (self.is_focused)())?;
        Some(RoomKey::of(&seat.game_id, &seat.room_id))
    }

    /// Whether somebody looks at the game right now.
    pub(crate) fn is_on_screen(self) -> bool {
        self.is_large() && (self.stages)() > 0
    }

    pub(super) const fn page(self) -> Page {
        self.page
    }

    /// What the page that is open is called, for whoever cannot see it.
    pub(super) fn title(self) -> String {
        let seat = self.seat.read();
        let Some(seat) = &*seat else {
            return String::new();
        };
        let game = self.game(&seat.game_id);
        game.map_or_else(|| seat.game_id.clone(), |game| game.name)
    }

    // --- What somebody does ---

    /// Takes a seat, and shows the game.
    pub(crate) fn sit(mut self, seat: Seat) {
        if self.seat.peek().as_ref() != Some(&seat) {
            self.seat.set(Some(seat));
        }
        self.is_focused.set(true);
    }

    /// Opens a room of a game and takes a seat in it.
    ///
    /// # Errors
    ///
    /// What the server says, or the game.
    pub(super) async fn create(self, game: String) -> Result<(), Failure> {
        let Some((api, table)) = self.server().zip(self.reach.peek().connected()) else {
            return Err(Failure::Unreachable);
        };
        let room = api.create_game_room(table.channel, &game).await?;
        // They left the call while it was opened.
        if self.reach.peek().table == Some(table) {
            self.sit(Seat::in_new_room(table.channel, game, room));
            self.load_rooms().await;
        }
        Ok(())
    }

    /// Goes into a room that is known by its ids, once this client is in the call of the
    /// channel. Says so if the room is gone by then.
    pub(crate) fn want(mut self, channel: ConversationId, game: &VoiceGame) {
        self.wanted.set(Some(Wanted {
            channel,
            game: game.game_id.clone(),
            room: game.room_id.clone(),
        }));
    }

    /// Leaves the room, and looks at what is left of it.
    pub(crate) fn quit(self) {
        self.leave();
        self.desk.spawn(self.refresh());
    }

    /// Takes the screen back from a game that has all of it, or gives it to that again.
    pub(crate) fn suspend(self, is_suspended: bool) {
        self.presenting.suspend(is_suspended);
    }

    /// Whether the game has the whole screen, without anything of the app.
    pub(crate) fn fills_screen(self) -> bool {
        self.is_large() && self.presenting.applied().is_immersive
    }

    /// Whether a game waits for the whole screen that somebody took back.
    pub(crate) fn can_fill_again(self) -> bool {
        self.presenting.can_return()
    }

    pub(crate) fn leave(mut self) {
        self.is_focused.set(false);
        self.seat.set(None);
    }

    /// Makes the game large, or a tile among the others.
    pub(crate) fn set_large(mut self, is_large: bool) {
        if *self.is_focused.peek() != is_large {
            self.is_focused.set(is_large);
        }
    }

    /// Another place shows the game, or one less.
    pub(super) fn present(mut self, is_shown: bool) {
        let stages = *self.stages.peek();
        self.stages.set(if is_shown {
            stages + 1
        } else {
            stages.saturating_sub(1)
        });
    }

    /// Something in a room is different.
    pub(crate) fn told(self, event: &ServerEvent) {
        let ServerEvent::GameUpdated {
            channel_id,
            game_id,
            room_id,
            ..
        } = event
        else {
            return;
        };
        let is_here = self.seat.peek().as_ref().is_some_and(|seat| {
            seat.channel == *channel_id && seat.game_id == *game_id && seat.room_id == *room_id
        });
        if is_here {
            self.page.tell(Fact::Changed);
        }
    }

    // --- The lists ---

    fn server(self) -> Option<Api> {
        self.desk.account.peek().clone()
    }

    /// Keeps the lists as the server has them.
    fn use_lists(mut self) {
        let table = use_memo(move || self.reach.read().table);
        let mut last = use_hook(|| CopyValue::new(None::<Table>));
        use_effect(move || {
            let (now, before) = (table(), *last.peek());
            last.set(now);
            if now == before {
                return;
            }
            let is_moot = self.wanted.peek().as_ref().is_some_and(|wanted| {
                let is_there = |table: Option<Table>| {
                    table.is_some_and(|table| table.channel == wanted.channel)
                };
                is_there(before) || now.is_some() && !is_there(now)
            });
            if is_moot {
                self.wanted.set(None);
            }
            // Another call: nothing of the last one counts.
            self.turns.with_mut(|(_, rooms)| *rooms += 1);
            self.rooms.set(Vec::new());
            self.leave();
            if now.map(|it| it.space) != before.map(|it| it.space) {
                self.turns.with_mut(|(games, _)| *games += 1);
                self.games.set(Vec::new());
            }
        });
        let known = self.known;
        let turns = use_memo(move || {
            let table = self.reach.read().connected()?;
            let known = known.read();
            let world = known.as_ref()?;
            Some((
                world.games_turn(table.space),
                world.game_rooms_turn(table.channel),
                table,
            ))
        });
        let games = use_memo(move || turns().map(|(games, _, table)| (games, table.space)));
        use_effect(move || {
            if games().is_some() {
                self.desk.spawn(self.load_games());
            }
        });
        let window = use_host();
        let window = use_watched(move || window.window());
        let is_visible = use_memo(move || window.read().is_visible);
        use_effect(move || {
            if turns().is_some() && is_visible() {
                self.desk.spawn(self.refresh());
            }
        });
        use_future(move || async move {
            loop {
                sleep(REFRESH).await;
                if *is_visible.peek() {
                    self.load_rooms().await;
                }
            }
        });
        // Whoever wants to be in a room goes there once the call is.
        let is_connected = use_memo(move || self.reach.read().connected().is_some());
        let _search = use_resource(move || {
            let (wanted, table, is_connected) = ((self.wanted)(), table(), is_connected());
            async move {
                if let Some(wanted) = wanted
                    && is_connected
                    && table.is_some_and(|table| table.channel == wanted.channel)
                {
                    self.search(&wanted).await;
                }
            }
        });
    }

    async fn load_games(mut self) {
        let Some((api, table)) = self.server().zip(self.reach.peek().table) else {
            return;
        };
        let turn = self.turns.peek().0 + 1;
        self.turns.with_mut(|turns| turns.0 = turn);
        let answer = api.available_games(table.space).await;
        if self.turns.peek().0 != turn {
            return;
        }
        match answer {
            Ok(games) => self.games.set(games),
            // Those that are known stay.
            Err(failure) => tracing::warn!(%failure, "no games to choose from"),
        }
    }

    async fn refresh(self) {
        self.load_rooms().await;
    }

    /// Whether they are the ones of now.
    async fn load_rooms(mut self) -> bool {
        let Some((api, table)) = self.server().zip(self.reach.peek().connected()) else {
            return false;
        };
        let turn = self.turns.peek().1 + 1;
        self.turns.with_mut(|turns| turns.1 = turn);
        let answer = api.game_rooms(table.channel).await;
        if self.turns.peek().1 != turn {
            return false;
        }
        match answer {
            Ok(rooms) => {
                if *self.rooms.peek() != rooms {
                    self.rooms.set(rooms);
                }
                true
            }
            Err(failure) => {
                tracing::warn!(%failure, "no rooms to choose from");
                false
            }
        }
    }

    async fn search(mut self, wanted: &Wanted) {
        for _ in 0..ATTEMPTS {
            if self.load_rooms().await {
                let room = {
                    let rooms = self.rooms.peek();
                    let mut rooms = rooms.iter();
                    rooms
                        .find(|it| it.game_id == wanted.game && it.room_id == wanted.room)
                        .cloned()
                };
                match room {
                    Some(room) => self.sit(Seat::in_room(wanted.channel, &room)),
                    None => self.desk.toasts.show(
                        Tone::Info,
                        self.desk.texts.get("errors:game_room_not_found"),
                    ),
                }
                break;
            }
            sleep(RETRY).await;
        }
        // Also when nobody answered: a game that opens minutes from now would come out of
        // nowhere.
        self.wanted.set(None);
    }

    // --- The page ---

    /// Keeps the page of the game open for as long as somebody plays, also while the call
    /// comes back.
    fn use_match(self) {
        let mut is_late = use_signal(|| false);
        let is_connected = use_memo(move || self.reach.read().connected().is_some());
        let _patience = use_resource(move || {
            let is_connected = is_connected();
            async move {
                is_late.set(false);
                if !is_connected {
                    sleep(PATIENCE).await;
                    is_late.set(true);
                }
            }
        });
        let open = use_memo(move || {
            let seat = (self.seat)()?;
            self.reach.read().holds(is_late()).then_some(seat)
        });
        use_effect(move || {
            let seat = open();
            // Opening one looks at who is there and at much else. A change of that is told to
            // the page, and must not open it again, as it would from in here.
            self.desk.spawn(async move {
                match seat {
                    Some(seat) => self.open(&seat),
                    None => self.close(),
                }
            });
        });
        // Others see who plays what.
        use_effect(move || {
            let game = self.seat.read().as_ref().map(|seat| VoiceGame {
                game_id: seat.game_id.clone(),
                room_id: seat.room_id.clone(),
                name: String::new(),
            });
            self.phone.act(|session, now| session.set_game(game, now));
        });
        let page = self.page;
        let has_failed = use_memo(move || page.look().has_failed);
        use_effect(move || {
            if has_failed() {
                self.connected(false);
                if now_ms() - *self.opened_ms.peek() >= LIVED_MS {
                    self.desk.spawn(async move { self.retry() });
                }
            }
        });
    }

    /// Opens the page again.
    pub(super) fn retry(self) {
        let seat = self.seat.peek().clone();
        if let Some(seat) = seat {
            self.open(&seat);
        }
    }

    fn close(mut self) {
        if self.page.is_there() {
            self.page.close();
            self.connected(false);
            self.presenting.request(None);
            self.passes_keys.set(false);
        }
    }

    fn open(mut self, seat: &Seat) {
        self.close();
        let Some(source) = self.source(seat) else {
            return;
        };
        self.opened_ms.set(now_ms());
        self.has_warned.set(false);
        self.page.open(PageSource::Game(Box::new(source)));
    }

    fn source(mut self, seat: &Seat) -> Option<GamePage> {
        let table = self.reach.peek().table?;
        let server = self.server()?.origin().to_string();
        let title = self.title();
        let capabilities = self.game(&seat.game_id);
        let name = kept_name(&seat.game_id);
        let stored = {
            let mut stored = self.stored.write();
            let values = stored
                .own
                .as_ref()
                .and_then(|own| own.load_or(&name, &format!("{ADOPTED}{name}")));
            stored.name = name;
            stored.values = values.unwrap_or_default();
            stored.values.clone()
        };
        let known = self.known.peek();
        let world = known.as_ref()?;
        let me = world.me();
        Some(GamePage {
            server,
            game_id: seat.game_id.clone(),
            version: seat.version.clone(),
            room_id: seat.room_id.clone(),
            channel_id: table.channel,
            space_id: table.space,
            title,
            user: Player {
                id: me.id,
                username: me.username.clone(),
                display_name: me.shown_name().to_owned(),
                avatar_url: me.avatar.clone(),
            },
            locale: self.desk.texts.language().code().to_owned(),
            reduced_motion: self.tastes.peek().less_motion,
            capabilities: capabilities.map_or_else(Default::default, |game| game.capabilities),
            features: seat.features,
            audio: self.audio(),
            obstacle: Some(Obstacle::Hidden),
            visibility: Visibility::Navigated,
            is_in_call: true,
            people: self.people(world),
            stored,
        })
    }

    fn audio(self) -> Audio {
        let session = self.phone.session();
        let session = session.read();
        let volume = self.phone.choices().read().effects_volume;
        Audio {
            is_deafened: session.is_deafened() || session.imposed().is_deafened,
            sfx_volume: f64::from(effect_volume(volume)) / 100.0,
        }
    }

    fn people(self, world: &World) -> People {
        let session = self.phone.session();
        let session = session.read();
        let person = |id| {
            let person = world.person(id);
            Person {
                display_name: person
                    .map_or_else(|| id.to_string(), |person| person.shown_name().to_owned()),
                avatar_url: person.and_then(|person| person.avatar.clone()),
            }
        };
        let people = participants(&session, world);
        let people = people.into_iter();
        people
            .map(|it| (it.id.to_string(), person(it.id)))
            .collect()
    }

    /// Tells the game what changes around it.
    fn use_facts(self) {
        let page = self.page;
        let audio = use_memo(move || self.audio());
        use_effect(move || page.tell(Fact::Audio(audio())));
        let known = self.known;
        let people = use_memo(move || {
            let has_page = page.is_open();
            let known = known.read();
            let world = known.as_ref().filter(|_| has_page);
            world.map_or_else(People::new, |world| self.people(world))
        });
        use_effect(move || page.tell(Fact::People(people())));
        let is_in_call = use_memo(move || self.is_connected());
        use_effect(move || page.tell(Fact::InCall(is_in_call())));
        let texts = self.desk.texts;
        let language = use_memo(move || texts.language());
        use_effect(move || page.tell(Fact::Locale(language().code().to_owned())));
        let capabilities = use_memo(move || {
            let seat = self.seat.read();
            let game = seat.as_ref().and_then(|seat| self.game(&seat.game_id));
            game.map(|game| game.capabilities)
        });
        use_effect(move || {
            if let Some(capabilities) = capabilities() {
                page.tell(Fact::Capabilities(capabilities));
            }
        });

        let view = use_view_of_game(&self);
        let visibility = use_memo(move || view.read().visibility());
        use_effect(move || {
            let _ = page.is_open();
            page.tell(Fact::Visibility(visibility()));
        });
        let obstacle = use_memo(move || view.read().obstacle());
        use_effect(move || {
            let _ = page.is_open();
            page.tell(Fact::Obstacle(obstacle()));
        });
        let is_playable = use_memo(move || view.read().is_playable() && self.may_have_keys());
        use_effect(move || {
            if is_playable() {
                page.focus();
            }
        });
        use_context_provider(|| IsPlayable(is_playable));
    }

    // --- What the game wants ---

    fn grant(mut self, wish: Wish) {
        match wish {
            Wish::Ready => {
                self.presenting.request(None);
                self.passes_keys.set(false);
                self.page.focus();
            }
            Wish::Ask(question) => self.desk.spawn(self.answer(question)),
            Wish::Admit => self.desk.spawn(self.admit()),
            Wish::Connected(is_connected) => self.connected(is_connected),
            Wish::Keep(key, value) => {
                let mut stored = self.stored.write();
                match value {
                    Some(value) => stored.values.insert(key, value),
                    None => stored.values.remove(&key),
                };
                if let Some(own) = &stored.own {
                    own.save(&stored.name, &stored.values);
                }
            }
            Wish::Leave => self.quit(),
            Wish::Minimize => self.set_large(false),
            Wish::Keys(codes) => {
                self.passes_keys.set(true);
                self.warn_about(&codes);
            }
            Wish::Key(code, is_down) => {
                // Otherwise the app heard it before the page did.
                if !self.library.peek().needs_input() {
                    self.call_keys.hear(&code, is_down);
                }
            }
            Wish::Present(wish) => {
                self.presenting.request(Some(wish));
                // Also when nothing changes. What takes longer follows on its own.
                let applied = self.library.peek().presented();
                let applied = *applied.peek();
                self.page.tell(Fact::Presentation(applied));
            }
        }
    }

    /// Whether the keyboard may go to the game by itself. One that keeps every key would take
    /// those of the call away.
    fn may_have_keys(self) -> bool {
        self.library.peek().needs_input()
            || (self.passes_keys)()
            || self
                .settings
                .read()
                .keybinds
                .iter()
                .all(|it| it.keys.is_empty())
    }

    fn connected(self, is_connected: bool) {
        self.phone
            .act(|session, now| session.set_game_connected(is_connected, now));
    }

    /// Whoever holds a key to speak hears once that the game wants the same.
    fn warn_about(mut self, codes: &[String]) {
        let settings = self.settings.peek();
        let talk = settings.keybinds.iter().find(|it| is_taken(it, codes));
        if let Some(talk) = talk.filter(|_| !*self.has_warned.peek()) {
            self.has_warned.set(true);
            let text = "voice:games.pushToTalkConflict";
            let text = self.desk.texts.fill(text, &[("key", &talk.label)]);
            self.desk.toasts.show(Tone::Info, text);
        }
    }

    async fn answer(self, question: Question) {
        let Some((api, seat)) = self.server().zip(self.seat.peek().clone()) else {
            return;
        };
        let room = room_of(&seat);
        let table = self.reach.peek().table;
        let answer = match question.endpoint {
            Endpoint::State => api.read_game_room(&room, &question.query).await,
            Endpoint::Command => {
                let body = question.body.as_ref();
                api.play_in_game_room(&room, &question.query, body).await
            }
            Endpoint::Ranking => match table {
                Some(Table { space, .. }) => {
                    api.game_ranking(space, &seat.game_id, &question.query)
                        .await
                }
                None => Err(Failure::Unreachable),
            },
        };
        self.reply(&seat, |id| {
            let answer = engine::Answer {
                request_id: question.request_id,
                result: result(answer),
            };
            PageOrder::Answer(id, answer)
        });
    }

    async fn admit(self) {
        let Some((api, seat)) = self.server().zip(self.seat.peek().clone()) else {
            return;
        };
        let answer = api.enter_game_room(&room_of(&seat)).await;
        let answer = answer.map_err(|failure| no_admission(&failure));
        self.reply(&seat, |id| PageOrder::Admission(id, answer));
    }

    /// Answers the page, unless another one took its place.
    fn reply(self, seat: &Seat, order: impl FnOnce(engine::PageId) -> PageOrder) {
        if self.seat.peek().as_ref() == Some(seat) {
            self.page.order(order);
        }
    }
}

/// Whether the game has the keyboard when nobody writes.
#[derive(Clone, Copy)]
pub(super) struct IsPlayable(pub(super) Memo<bool>);

/// What is between a game and whoever plays it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each can be true or not on its own"
)]
struct Sight {
    /// Whether anything of the app is seen.
    is_app_visible: bool,
    is_app_in_front: bool,
    is_large: bool,
    has_stage: bool,
    is_covered: bool,
    is_connected: bool,
    is_deafened: bool,
}

impl Sight {
    const fn visibility(self) -> Visibility {
        if !self.is_app_visible {
            Visibility::PageHidden
        } else if !self.is_large {
            Visibility::Minimized
        } else if !self.has_stage {
            Visibility::Navigated
        } else {
            Visibility::Shown
        }
    }

    const fn obstacle(self) -> Option<Obstacle> {
        if !self.visibility().is_shown() {
            Some(Obstacle::Hidden)
        } else if !self.is_app_in_front {
            Some(Obstacle::Window)
        } else if self.is_covered {
            Some(Obstacle::Covered)
        } else if !self.is_connected {
            Some(Obstacle::Reconnecting)
        } else if self.is_deafened {
            Some(Obstacle::Deafened)
        } else {
            None
        }
    }

    const fn is_playable(self) -> bool {
        self.visibility().is_shown() && self.is_app_in_front && !self.is_covered
    }
}

fn use_view_of_game(arcade: &Arcade) -> Memo<Sight> {
    let arcade = *arcade;
    let window = use_host();
    let window = use_watched(move || window.window());
    let layers: Layers = use_layers();
    let look: Look = use_look();
    let board = use_board();
    use_memo(move || {
        let window = window.read();
        Sight {
            is_app_visible: window.is_visible,
            is_app_in_front: window.is_in_front,
            is_large: arcade.is_large(),
            has_stage: (arcade.stages)() > 0,
            is_covered: layers.has_dialog() || board.is_open() || (look.has_chat)(),
            is_connected: arcade.is_connected(),
            is_deafened: arcade.audio().is_deafened,
        }
    })
}

/// Whether a game that uses these keys takes the one that is held to speak.
fn is_taken(keybind: &Keybind, codes: &[String]) -> bool {
    keybind.action == KeyAction::PushToTalk
        && !keybind.keys.is_empty()
        && keybind.keys.iter().all(|key| codes.contains(key))
}

fn room_of(seat: &Seat) -> RoomPath<'_> {
    RoomPath {
        channel: seat.channel,
        game: &seat.game_id,
        room: &seat.room_id,
    }
}

fn result(answer: Result<Value, Failure>) -> Result<Value, Refusal> {
    answer.map_err(|failure| match failure {
        Failure::Refused(refusal) => Refusal {
            status: refusal.status,
            message: refusal.code.map_or_else(
                || format!("HTTP {}", refusal.status),
                |code| code.text().to_owned(),
            ),
            code: refusal.code.map(|code| code.as_str().to_owned()),
        },
        failure => Refusal {
            status: 500,
            message: failure.to_string(),
            code: None,
        },
    })
}

fn no_admission(failure: &Failure) -> NoAdmission {
    let is_forbidden = matches!(
        failure,
        Failure::Refused(refusal) if refusal.code == Some(ErrorCode::Forbidden)
    );
    if is_forbidden {
        NoAdmission::NotPermitted
    } else {
        // The call is not ready yet, or the server starts again.
        NoAdmission::Later
    }
}

/// The name of what a game keeps, for one account.
fn kept_name(game: &str) -> String {
    format!("game-{}", escaped(game))
}

/// What a game kept in the client before this one, where it was for everybody on the device,
/// with the name it has here.
pub(crate) fn adopted_values(
    game: &str,
    values: &BTreeMap<String, String>,
) -> Option<(String, String)> {
    let text = serde_json::to_string(values).ok()?;
    Some((format!("{ADOPTED}{}", kept_name(game)), text))
}

/// A name for a file. Letters that a disk could take as something else are written as numbers.
fn escaped(id: &str) -> String {
    let mut name = String::new();
    for letter in id.chars() {
        if letter.is_ascii_lowercase() || letter.is_ascii_digit() || letter == '-' {
            name.push(letter);
        } else {
            name.extend(format!("_{:x}", u32::from(letter)).chars());
        }
    }
    name
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap as Details;

    use rstest::rstest;
    use veyvox_client::api::Refusal as Refused;

    use super::*;

    const TABLE: Table = Table {
        space: SpaceId::new(1),
        channel: ConversationId::new(2),
    };
    const PLAYING: Sight = Sight {
        is_app_visible: true,
        is_app_in_front: true,
        is_large: true,
        has_stage: true,
        is_covered: false,
        is_connected: true,
        is_deafened: false,
    };

    #[rstest]
    #[case::nothing(PLAYING, None)]
    #[case::minimized(Sight { is_large: false, is_app_in_front: false, ..PLAYING }, Some(Obstacle::Hidden))]
    #[case::another_window(Sight { is_app_in_front: false, is_covered: true, ..PLAYING }, Some(Obstacle::Window))]
    #[case::dialog(Sight { is_covered: true, is_connected: false, ..PLAYING }, Some(Obstacle::Covered))]
    #[case::no_call(Sight { is_connected: false, is_deafened: true, ..PLAYING }, Some(Obstacle::Reconnecting))]
    #[case::deaf(Sight { is_deafened: true, ..PLAYING }, Some(Obstacle::Deafened))]
    fn a_game_learns_the_first_thing_that_is_in_the_way(
        #[case] sight: Sight,
        #[case] obstacle: Option<Obstacle>,
    ) {
        assert_eq!(sight.obstacle(), obstacle);
    }

    #[rstest]
    #[case(Sight { is_app_visible: false, is_large: false, ..PLAYING }, Visibility::PageHidden)]
    #[case(Sight { is_large: false, has_stage: false, ..PLAYING }, Visibility::Minimized)]
    #[case(Sight { has_stage: false, ..PLAYING }, Visibility::Navigated)]
    #[case(PLAYING, Visibility::Shown)]
    fn a_game_learns_what_took_it_off_the_screen(
        #[case] sight: Sight,
        #[case] visibility: Visibility,
    ) {
        assert_eq!(sight.visibility(), visibility);
        assert_eq!(sight.is_playable(), visibility.is_shown());
    }

    #[rstest]
    #[case::connected(Connection::Connected, true, true)]
    #[case::coming_back(Connection::Reconnecting, false, true)]
    #[case::too_late(Connection::Reconnecting, true, false)]
    #[case::over(Connection::None, false, false)]
    fn a_game_waits_a_while_for_its_call(
        #[case] connection: Connection,
        #[case] is_late: bool,
        #[case] holds: bool,
    ) {
        let reach = Reach {
            table: Some(TABLE),
            connection,
        };
        assert_eq!(reach.holds(is_late), holds);
        assert!(
            !Reach {
                table: None,
                ..reach
            }
            .holds(is_late)
        );
    }

    fn refused(status: u16, code: Option<ErrorCode>) -> Failure {
        Failure::Refused(Refused {
            status,
            code,
            details: Details::new(),
            retry_after: None,
        })
    }

    #[test]
    fn only_a_game_that_may_not_connect_gives_up() {
        let forbidden = refused(403, Some(ErrorCode::Forbidden));
        let not_yet = refused(403, Some(ErrorCode::GameVoiceRequired));

        assert_eq!(no_admission(&forbidden), NoAdmission::NotPermitted);
        assert_eq!(no_admission(&not_yet), NoAdmission::Later);
        assert_eq!(no_admission(&Failure::Unreachable), NoAdmission::Later);
    }

    #[test]
    fn a_game_hears_why_the_server_said_no() {
        let refusal = result(Err(refused(404, Some(ErrorCode::GameRoomNotFound)))).unwrap_err();
        assert_eq!(refusal.status, 404);
        assert_eq!(refusal.code.as_deref(), Some("game_room_not_found"));

        let failure = result(Err(Failure::Unreachable)).unwrap_err();
        assert_eq!((failure.status, failure.code), (500, None));
    }

    #[rstest]
    #[case(&["KeyV"], &["KeyV", "KeyW"], true)]
    #[case(&["ControlLeft", "KeyV"], &["KeyV"], false)]
    #[case(&[], &["KeyV"], false)]
    fn a_game_takes_a_key_only_with_all_that_are_held(
        #[case] held: &[&str],
        #[case] codes: &[&str],
        #[case] expected: bool,
    ) {
        let owned = |keys: &[&str]| keys.iter().map(|key| (*key).to_owned()).collect::<Vec<_>>();
        let keybind = Keybind {
            action: KeyAction::PushToTalk,
            keys: owned(held),
            button: None,
            label: "V".to_owned(),
        };
        assert_eq!(is_taken(&keybind, &owned(codes)), expected);
    }

    #[test]
    fn what_a_game_keeps_has_a_name_that_every_disk_takes() {
        assert_eq!(escaped("word-race-2"), "word-race-2");
        assert_eq!(escaped("../A"), "_2e_2e_2f_41");
    }
}
