//! What a game may ask for, and what it hears.
//!
//! [`Game`] has everything about a game that is open but the page itself, the network and
//! the clock. Whoever shows the page hands on what it says ([`Game::said`]) and does what
//! [`Game::take`] says. The messages are those of `docs/systems/games-platform.md`; games
//! are written by others, so nothing in them is taken as it is.

mod read;
mod sound;

use std::{
    collections::{BTreeMap, VecDeque},
    time::Duration,
};

use serde::Serialize;
use serde_json::{Map, Value, json};
use veyvox_protocol::games::Admission;

pub use self::sound::Sound;
use self::{read::Said, sound::Sounds};
use crate::{
    engine::{Answer, Endpoint, Fact, GamePage, Obstacle, Question, Visibility, Wish},
    realtime::{
        Data, Do, Heard, NoAdmission, Route, Session, Trouble, Way,
        wire::{MAX_FAST, MAX_RELIABLE},
    },
};

/// The version of these messages.
const PROTOCOL_VERSION: u8 = 1;
/// What a key of something that is kept may have, in UTF-16 units as JavaScript counts.
const MAX_STORED_KEY: usize = 128;
/// What is kept under one key, in bytes.
const MAX_STORED_VALUE: usize = 32 * 1024;
/// Everything a game keeps, in bytes.
const MAX_STORED: usize = 1024 * 1024;

/// What our page does. It gets it as JSON, with the bytes beside.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum ToPage {
    /// Hands a message to the game.
    Tell {
        /// What.
        message: Value,
    },
    /// Hands a message about the connection to the game, through its port if it has one.
    Pass {
        /// What. The bytes of one that has them are beside it.
        message: Heard,
    },
    /// Says that the connection is there to be used.
    Open {
        /// The answer to the game.
        message: Value,
        /// Whether the game gets a port with it.
        port: bool,
        /// Whether players are connected directly where that works. The own id then.
        direct: Option<String>,
    },
    /// Forgets the port and the direct connections.
    Shut,
    /// Who tells the own address, for connecting directly.
    Stun {
        /// The address of that server.
        address: Option<String>,
    },
    /// Another player says how to connect directly.
    Signal {
        /// Who.
        from: String,
        /// What only our page understands.
        signal: Value,
    },
    /// Something about sounds.
    Sound(Sound),
}

/// What a [`Game`] wants done.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// By our page.
    Page(ToPage),
    /// By the app.
    Wish(Wish),
    /// To connect, within this time.
    Connect(Admission, Route, Duration),
    /// To send this.
    Send(Vec<u8>, Way),
    /// To end the connection, or the attempt.
    HangUp,
}

/// Who said something.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Speaker {
    /// The game.
    Game,
    /// Our page, about direct connections.
    Page,
}

/// A game that is open.
#[derive(Debug)]
pub struct Game {
    page: GamePage,
    sounds: Sounds,
    session: Option<Session>,
    has_only_relay: bool,
    todo: VecDeque<Act>,
}

impl Game {
    /// The one on this page.
    #[must_use]
    pub fn new(page: GamePage, has_only_relay: bool) -> Self {
        Self {
            sounds: Sounds::default(),
            session: None,
            has_only_relay,
            todo: VecDeque::new(),
            page,
        }
    }

    /// The next thing to do, until there is nothing. Asked after everything that is said.
    pub fn take(&mut self) -> Option<Act> {
        self.todo.pop_front()
    }

    /// The page said something: JSON, and bytes that belong to it.
    pub fn said(&mut self, speaker: Speaker, json: &str, bytes: Option<Vec<u8>>, now: Duration) {
        let Ok(Value::Object(message)) = serde_json::from_str(json) else {
            return;
        };
        match speaker {
            Speaker::Game => {
                if let Some(said) = Said::read(message, bytes) {
                    self.hear(said, now);
                }
            }
            Speaker::Page => {
                if let (Some(to), Some(signal), Some(session)) = (
                    message.get("to").and_then(Value::as_str),
                    message.get("signal"),
                    &mut self.session,
                ) {
                    session.signal(to, signal);
                    self.go_on();
                }
            }
        }
    }

    fn hear(&mut self, said: Said, now: Duration) {
        match said {
            Said::Ready => {
                // A page that starts over knows nothing of what its predecessor opened.
                self.close(now);
                self.wish(Wish::Ready);
                self.tell(self.start());
            }
            Said::Ask(question) => self.wish(Wish::Ask(question)),
            Said::BadQuestion(request_id) => self.tell(json!({
                "type": "host:api_response",
                "requestId": request_id,
                "ok": false,
                "status": 400,
                "error": "Invalid endpoint or method",
                "code": "invalid_body",
            })),
            Said::Read { request_id, key } => self.tell_stored(&request_id, &key),
            Said::Keep {
                request_id,
                key,
                value,
            } => {
                self.keep(&key, value);
                if let Some(request_id) = request_id {
                    self.tell_stored(&request_id, &key);
                }
            }
            Said::Play(sound) => {
                let sound = self.sounds.play(sound, &self.page);
                self.sound(sound);
            }
            Said::Music(music) => {
                let sound = self.sounds.music(music, &self.page);
                self.sound(sound);
            }
            Said::Leave => self.wish(Wish::Leave),
            Said::Minimize => self.wish(Wish::Minimize),
            Said::Key(code, is_down) => self.wish(Wish::Key(code, is_down)),
            Said::Keys(codes) => self.wish(Wish::Keys(codes)),
            Said::Present(presentation) => self.wish(Wish::Present(presentation)),
            Said::Open { request_id, port } => self.open(&request_id, port, now),
            Said::Close => self.close(now),
            Said::Send(parcel) => {
                if let Some(session) = &mut self.session {
                    session.send(&parcel, now);
                    self.go_on();
                } else {
                    let code = if self.page.features.is_realtime {
                        Trouble::Closed
                    } else {
                        Trouble::NotPermitted
                    };
                    self.pass(Heard::Error { code });
                }
            }
        }
    }

    /// Something changed.
    pub fn learn(&mut self, fact: Fact) {
        match fact {
            Fact::Audio(audio) => {
                if self.page.audio == audio {
                    return;
                }
                let before = std::mem::replace(&mut self.page.audio, audio);
                let mut message = written(&audio);
                message.insert("type".to_owned(), "host:audio_changed".into());
                self.tell(message.into());
                let sound = self.sounds.follow(before.is_deafened, &self.page);
                self.sound(sound);
            }
            Fact::Obstacle(obstacle) => self.set_obstacle(obstacle),
            Fact::Visibility(visibility) => {
                let was_shown = self.page.visibility.is_shown();
                self.page.visibility = visibility;
                // Why it is gone matters once, when it goes.
                if visibility.is_shown() != was_shown {
                    self.tell(json!({
                        "type": "host:visibility_changed",
                        "visible": visibility.is_shown(),
                        "reason": reason(visibility),
                    }));
                }
            }
            Fact::Locale(locale) => {
                if self.page.locale != locale {
                    self.tell(json!({ "type": "host:locale_changed", "locale": locale }));
                    self.page.locale = locale;
                }
            }
            Fact::People(people) => {
                if self.page.people != people {
                    self.page.people.clone_from(&people);
                    if let Some(session) = &mut self.session {
                        session.set_people(people);
                        self.go_on();
                    }
                }
            }
            Fact::InCall(is_in_call) => self.page.is_in_call = is_in_call,
            Fact::Capabilities(capabilities) => self.page.capabilities = capabilities,
            Fact::Presentation(presentation) => {
                let mut message = written(&presentation);
                message.insert("type".to_owned(), "host:presentation_changed".into());
                self.tell(message.into());
            }
            Fact::Changed => self.tell(json!({
                "type": "host:ws_invalidated",
                "channelId": self.page.channel_id,
                "gameId": self.page.game_id,
                "roomId": self.page.room_id,
            })),
        }
    }

    fn set_obstacle(&mut self, obstacle: Option<Obstacle>) {
        if self.page.obstacle == obstacle {
            return;
        }
        let was_focused = self.page.obstacle.is_none();
        self.page.obstacle = obstacle;
        let mut message = json!({
            "type": "host:focus_changed",
            "focused": obstacle.is_none(),
        });
        if let Some(obstacle) = obstacle {
            message["reason"] = json!(obstacle);
        }
        self.tell(message);
        let sound = self.sounds.follow(!was_focused, &self.page);
        self.sound(sound);
    }

    /// The server answered.
    pub fn answered(&mut self, answer: Answer) {
        let Answer { request_id, result } = answer;
        self.tell(match result {
            Ok(data) => json!({
                "type": "host:api_response",
                "requestId": request_id,
                "ok": true,
                "status": 200,
                "data": data,
            }),
            Err(refusal) => {
                let mut message = json!({
                    "type": "host:api_response",
                    "requestId": request_id,
                    "ok": false,
                    "status": refusal.status,
                    "error": refusal.message,
                });
                if let Some(code) = refusal.code {
                    message["code"] = code.into();
                }
                message
            }
        });
    }

    /// The server lets somebody in to the other players, or not.
    pub fn admitted(&mut self, admission: Result<Admission, NoAdmission>, now: Duration) {
        if let Some(session) = &mut self.session {
            if self.page.features.is_direct {
                let address = admission.as_ref().ok().and_then(|it| it.stun.clone());
                self.todo.push_back(Act::Page(ToPage::Stun { address }));
            }
            session.admitted(admission, now);
            self.go_on();
        }
    }

    /// There is a connection.
    pub fn connected(&mut self, now: Duration) {
        self.with_session(|session| session.connected(now));
    }

    /// There is none any more, or it did not come about.
    pub fn lost(&mut self, now: Duration) {
        self.with_session(|session| session.lost(now));
    }

    /// Something arrived.
    pub fn receive(&mut self, message: &[u8], way: Way, now: Duration) {
        self.with_session(|session| session.receive(message, way, now));
    }

    /// Time went by, about [`TICK`](crate::realtime::TICK). `is_behind` says whether fast
    /// messages wait to be sent.
    pub fn tick(&mut self, is_behind: bool, now: Duration) {
        self.with_session(|session| session.tick(is_behind, now));
    }

    /// Whether time matters: there is a connection, or one is made.
    #[must_use]
    pub const fn needs_ticks(&self) -> bool {
        self.session.is_some()
    }

    fn with_session(&mut self, change: impl FnOnce(&mut Session)) {
        if let Some(session) = &mut self.session {
            change(session);
            self.go_on();
        }
    }

    fn start(&self) -> Value {
        let page = &self.page;
        let mut features = json!({
            "visibility": 1,
            "keyEvents": 1,
            "presentation": 1,
            "registeredSfx": 1,
            "focusReason": 1,
        });
        if page.features.is_realtime {
            for (name, value) in written(&page.features) {
                features[name] = value;
            }
            features["realtimeStats"] = 1.into();
            features["realtimePort"] = 1.into();
        }
        let mut message = json!({
            "type": "host:init",
            "protocolVersion": PROTOCOL_VERSION,
            "gameId": page.game_id,
            "version": page.version,
            "roomId": page.room_id,
            "channelId": page.channel_id,
            "spaceId": page.space_id,
            "user": page.user,
            "locale": page.locale,
            "reducedMotion": page.reduced_motion,
            "audio": page.audio,
            "focused": page.obstacle.is_none(),
            "visible": page.visibility.is_shown(),
            "capabilities": page.capabilities,
            "features": features,
        });
        if let Some(obstacle) = page.obstacle {
            message["focusReason"] = json!(obstacle);
        }
        message
    }

    fn open(&mut self, request_id: &str, port: bool, now: Duration) {
        let refusal = if !self.page.features.is_realtime {
            Some(Trouble::NotPermitted)
        } else if !self.page.is_in_call {
            Some(Trouble::Closed)
        } else {
            None
        };
        let mut message = json!({
            "type": "host:realtime_opened",
            "requestId": request_id,
            "ok": refusal.is_none(),
            "selfId": self.page.user.id,
            "maxFastBytes": MAX_FAST,
            "maxReliableBytes": MAX_RELIABLE,
        });
        if let Some(code) = refusal {
            message["code"] = json!(code);
            self.tell(message);
            return;
        }
        if !port && let Some(session) = &mut self.session {
            session.repeat(now);
            self.tell(message);
            self.go_on();
            return;
        }

        // The page of the game started over, and its port went with the old one.
        self.drop_session();
        let direct = self
            .page
            .features
            .is_direct
            .then(|| self.page.user.id.to_string());
        self.todo.push_back(Act::Page(ToPage::Open {
            message,
            port,
            direct,
        }));
        self.session = Some(Session::new(
            self.page.people.clone(),
            self.has_only_relay,
            now,
        ));
        self.wish(Wish::Connected(true));
        self.go_on();
    }

    /// Ends the connection. The game can open it again.
    fn close(&mut self, now: Duration) {
        self.with_session(|session| session.close(now));
        self.drop_session();
    }

    fn drop_session(&mut self) {
        if let Some(session) = self.session.take() {
            if !session.is_closed() {
                self.todo.push_back(Act::HangUp);
            }
            self.todo.push_back(Act::Page(ToPage::Shut));
            self.wish(Wish::Connected(false));
        }
    }

    /// Does what the session says.
    fn go_on(&mut self) {
        while let Some(it) = self.session.as_mut().and_then(Session::take) {
            match it {
                Do::Tell(heard) => self.pass(heard),
                // The app says so if whoever plays left the call.
                Do::Admit => self.wish(Wish::Admit),
                Do::Connect(admission, route, patience) => {
                    self.todo
                        .push_back(Act::Connect(admission, route, patience));
                }
                Do::Send(message, way) => self.todo.push_back(Act::Send(message, way)),
                Do::HangUp => self.todo.push_back(Act::HangUp),
                Do::Signal(from, signal) => {
                    if self.page.features.is_direct {
                        self.todo
                            .push_back(Act::Page(ToPage::Signal { from, signal }));
                    }
                }
            }
        }
    }

    fn tell_stored(&mut self, request_id: &str, key: &str) {
        self.tell(json!({
            "type": "host:storage_response",
            "requestId": request_id,
            "key": key,
            "value": self.page.stored.get(key),
        }));
    }

    fn keep(&mut self, key: &str, value: Option<String>) {
        if !read::is_short(key, MAX_STORED_KEY) {
            return;
        }
        let Some(value) = value else {
            if self.page.stored.remove(key).is_some() {
                self.wish(Wish::Keep(key.to_owned(), None));
            }
            return;
        };
        let others = size_without(&self.page.stored, key);
        if value.len() > MAX_STORED_VALUE || others + key.len() + value.len() > MAX_STORED {
            return;
        }
        if self.page.stored.get(key) != Some(&value) {
            self.page.stored.insert(key.to_owned(), value.clone());
            self.wish(Wish::Keep(key.to_owned(), Some(value)));
        }
    }

    fn tell(&mut self, message: Value) {
        self.todo.push_back(Act::Page(ToPage::Tell { message }));
    }

    fn pass(&mut self, message: Heard) {
        self.todo.push_back(Act::Page(ToPage::Pass { message }));
    }

    fn wish(&mut self, wish: Wish) {
        self.todo.push_back(Act::Wish(wish));
    }

    fn sound(&mut self, sound: Option<Sound>) {
        self.todo
            .extend(sound.map(|it| Act::Page(ToPage::Sound(it))));
    }
}

impl ToPage {
    /// As our page gets it: JSON, and the bytes that belong to it.
    #[must_use]
    pub fn write(self) -> (String, Option<Vec<u8>>) {
        let json = serde_json::to_string(&self).unwrap_or_default();
        let bytes = match self {
            Self::Pass {
                message:
                    Heard::Message {
                        data: Data::Bytes(bytes),
                        ..
                    },
            } => Some(bytes),
            _ => None,
        };
        (json, bytes)
    }
}

fn size_without(stored: &BTreeMap<String, String>, key: &str) -> usize {
    stored
        .iter()
        .filter(|(it, _)| *it != key)
        .map(|(key, value)| key.len() + value.len())
        .sum()
}

/// The fields of something that has some.
fn written(value: &impl Serialize) -> Map<String, Value> {
    match serde_json::to_value(value) {
        Ok(Value::Object(fields)) => fields,
        _ => Map::new(),
    }
}

/// Why a game is seen or not, as games know it.
const fn reason(visibility: Visibility) -> &'static str {
    match visibility {
        Visibility::Shown => "shown",
        Visibility::Minimized => "minimized",
        Visibility::Navigated => "navigated",
        Visibility::PageHidden => "page_hidden",
    }
}

/// Only what a room, or its space, has.
const fn has_body(endpoint: Endpoint) -> bool {
    matches!(endpoint, Endpoint::Command)
}

fn question(
    request_id: String,
    endpoint: Endpoint,
    query: BTreeMap<String, String>,
    body: Option<Value>,
) -> Question {
    Question {
        request_id,
        endpoint,
        query,
        body: body.filter(|_| has_body(endpoint)),
    }
}

#[cfg(test)]
pub(crate) mod tests;
