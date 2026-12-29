//! Keys on Wayland, where the desktop owns them.
//!
//! The app says once which things there are, and people choose keys for them in a window of
//! the desktop. The desktop remembers them; every start makes a new session and binds the
//! same things to it. `org.freedesktop.portal.GlobalShortcuts` tells when they are pressed.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::Path,
    sync::Arc,
    time::Duration,
};

use parking_lot::Mutex;
use tokio::{sync::Notify, task::JoinHandle, time::timeout};
use zbus::{
    Connection, MatchRule, Message, MessageStream,
    export::futures_util::StreamExt as _,
    fdo::DBusProxy,
    message::Type,
    names::{BusName, InterfaceName, MemberName, WellKnownName},
    zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Type as BusType, Value},
};

use super::Press;

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PLACE: &str = "/org/freedesktop/portal/desktop";
const SHORTCUTS: &str = "org.freedesktop.portal.GlobalShortcuts";
const REGISTRY: &str = "org.freedesktop.host.portal.Registry";
const REQUEST: &str = "org.freedesktop.portal.Request";
const SESSION: &str = "org.freedesktop.portal.Session";
const BUS: &str = "org.freedesktop.DBus";

/// How long a program may take to answer.
const ANSWER: Duration = Duration::from_secs(15);
/// How long a person may take to choose keys.
const CHOICE: Duration = Duration::from_secs(120);

type Options<'a> = HashMap<&'a str, Value<'a>>;
type Results = HashMap<String, OwnedValue>;

/// Whether the desktop owns the keys.
#[must_use]
pub fn is_needed() -> bool {
    let is_set = |name| std::env::var_os(name).is_some_and(|it| !it.is_empty());
    std::env::var_os("XDG_SESSION_TYPE").is_some_and(|it| it == "wayland")
        || is_set("WAYLAND_DISPLAY")
}

/// Something that people can choose keys for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcut<A> {
    /// What the keys are for.
    pub action: A,
    /// What the desktop remembers it by. It never changes.
    pub id: &'static str,
    /// What people read.
    pub description: String,
}

/// What the desktop says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News<A> {
    /// It is asked, and maybe asks whoever uses it.
    Pending,
    /// These have keys, and that is how they read.
    Ready(BTreeMap<A, String>),
    /// There is no answer, or none any more.
    Unavailable,
    /// Something began or ended.
    Press(Press<A>),
}

/// A connection to the desktop. Without it the keys do nothing.
pub struct Portal<A: Copy + Ord> {
    task: JoinHandle<()>,
    refresh: Arc<Notify>,
    heard: Arc<Told<A>>,
}

impl<A: Copy + Ord + Send + Sync + 'static> Portal<A> {
    /// Asks the desktop. `tell` must not wait. Needs a tokio runtime.
    pub fn open(
        app_id: String,
        shortcuts: Vec<Shortcut<A>>,
        tell: impl Fn(News<A>) + Send + Sync + 'static,
    ) -> Self {
        Self::start(shortcuts, tell, async move {
            let connection = Connection::session().await?;
            // A sandbox says itself who the app is, and refuses to be told.
            let is_boxed =
                std::env::var_os("FLATPAK_ID").is_some() || Path::new("/.flatpak-info").exists();
            if !is_boxed {
                register(&connection, &app_id).await?;
            }
            Ok(connection)
        })
    }

    fn start(
        shortcuts: Vec<Shortcut<A>>,
        tell: impl Fn(News<A>) + Send + Sync + 'static,
        connection: impl Future<Output = Result<Connection, Error>> + Send + 'static,
    ) -> Self {
        let refresh = Arc::new(Notify::new());
        let heard = Arc::new(Told {
            tell: Box::new(tell),
            active: Mutex::new(Some(BTreeSet::new())),
        });
        (heard.tell)(News::Pending);
        let task = tokio::spawn({
            let (refresh, told) = (Arc::clone(&refresh), Arc::clone(&heard));
            async move {
                let result = async {
                    let connection = connection.await?;
                    let mut talk = Talk::new(connection, shortcuts, Arc::clone(&told)).await?;
                    talk.bind().await?;
                    talk.follow(&refresh).await
                };
                if let Err(error) = result.await {
                    tracing::warn!(%error, "the desktop gives the app no keys");
                }
                told.end_all();
                (told.tell)(News::Unavailable);
            }
        });
        Self {
            task,
            refresh,
            heard,
        }
    }
}

impl<A: Copy + Ord> Portal<A> {
    /// Asks which keys there are now. Some desktops do not tell when somebody changes them.
    pub fn refresh(&self) {
        self.refresh.notify_one();
    }
}

impl<A: Copy + Ord> Drop for Portal<A> {
    fn drop(&mut self) {
        // The desktop ends the session together with the connection.
        self.task.abort();
        self.heard.end_all();
    }
}

/// What has been told, so that everything that began also ends.
struct Told<A> {
    tell: Box<dyn Fn(News<A>) + Send + Sync>,
    /// What goes on. It stays locked while something is told, so that an end never comes
    /// before its beginning. `None` once everything is over.
    active: Mutex<Option<BTreeSet<A>>>,
}

impl<A: Copy + Ord> Told<A> {
    fn press(&self, action: A, is_down: bool) {
        let mut active = self.active.lock();
        let is_new = active.as_mut().is_some_and(|active| {
            if is_down {
                active.insert(action)
            } else {
                active.remove(&action)
            }
        });
        if is_new {
            (self.tell)(News::Press(Press { action, is_down }));
        }
    }

    fn active(&self) -> Vec<A> {
        let active = self.active.lock();
        active.iter().flatten().copied().collect()
    }

    fn end_all(&self) {
        let mut active = self.active.lock();
        for action in active.take().into_iter().flatten() {
            let is_down = false;
            (self.tell)(News::Press(Press { action, is_down }));
        }
    }
}

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error(transparent)]
    Bus(#[from] zbus::Error),
    #[error("the portal left something out: {0}")]
    Incomplete(&'static str),
    #[error("nobody allowed it")]
    Denied,
    #[error("the portal took too long")]
    Slow,
    #[error("the portal ended it")]
    Closed,
}

impl From<zbus::fdo::Error> for Error {
    fn from(error: zbus::fdo::Error) -> Self {
        Self::Bus(error.into())
    }
}

/// What the portal says by itself.
enum Event {
    Response(OwnedObjectPath, u32, Results),
    /// `Activated` or `Deactivated`.
    Pressed(String, bool),
    Changed,
    Closed,
}

struct Talk<A: Copy + Ord> {
    connection: Connection,
    messages: MessageStream,
    /// The program that is the portal now. Nobody else can speak for it.
    owner: Option<String>,
    session: Option<OwnedObjectPath>,
    shortcuts: Vec<Shortcut<A>>,
    /// How the keys read that were told last.
    keys: BTreeMap<A, String>,
    /// Somebody changed them since they were asked for.
    has_changed: bool,
    told: Arc<Told<A>>,
    asked: u32,
}

impl<A: Copy + Ord> Talk<A> {
    async fn new(
        connection: Connection,
        shortcuts: Vec<Shortcut<A>>,
        told: Arc<Told<A>>,
    ) -> Result<Self, Error> {
        let messages = MessageStream::from(&connection);
        let owner = if connection.is_bus() {
            Some(within(find(&connection)).await?)
        } else {
            None
        };
        Ok(Self {
            connection,
            messages,
            owner,
            session: None,
            shortcuts,
            keys: BTreeMap::new(),
            has_changed: false,
            told,
            asked: 0,
        })
    }

    /// Makes a session, and says what there are keys for.
    async fn bind(&mut self) -> Result<(), Error> {
        let options = HashMap::from([("session_handle_token", Value::from("veyvox"))]);
        let results = self
            .ask("CreateSession", options, |options| (options,))
            .await?;
        let session: String = result(results, "session_handle")?;
        let session =
            OwnedObjectPath::try_from(session).map_err(|_| Error::Incomplete("session_handle"))?;
        self.session = Some(session.clone());

        let described: Vec<(&str, Options<'static>)> = self
            .shortcuts
            .iter()
            .map(|it| {
                let description = Value::from(it.description.clone());
                (it.id, HashMap::from([("description", description)]))
            })
            .collect();
        let bound = self
            .ask("BindShortcuts", HashMap::new(), |options| {
                (&session, &described, "", options)
            })
            .await?;
        self.note(bound)
    }

    /// Tells about keys until the desktop ends it.
    async fn follow(&mut self, refresh: &Notify) -> Result<(), Error> {
        loop {
            if std::mem::take(&mut self.has_changed) {
                self.list().await?;
                continue;
            }
            tokio::select! {
                event = next(&mut self.messages, self.owner.as_deref(), self.session.as_ref()) => {
                    self.handle(event)?;
                }
                () = refresh.notified() => self.has_changed = true,
            }
        }
    }

    /// A signal may be about some of the keys only, so all of them are asked for.
    async fn list(&mut self) -> Result<(), Error> {
        let session = self.session.clone().ok_or(Error::Closed)?;
        let results = self
            .ask("ListShortcuts", HashMap::new(), |options| {
                (&session, options)
            })
            .await?;
        self.note(results)
    }

    fn note(&mut self, results: Results) -> Result<(), Error> {
        let listed: Vec<(String, Results)> = result(results, "shortcuts")?;
        let mut keys = BTreeMap::new();
        for (id, mut about) in listed {
            if let Some(shortcut) = self.shortcuts.iter().find(|it| it.id == id) {
                let label = about.remove("trigger_description");
                let label = label.and_then(|it| String::try_from(it).ok());
                keys.insert(shortcut.action, label.unwrap_or_default());
            }
        }
        // Nobody tells any more that keys go up which are for something else now.
        for action in self.told.active() {
            if self.keys.get(&action) != keys.get(&action) {
                self.told.press(action, false);
            }
        }
        self.keys.clone_from(&keys);
        (self.told.tell)(News::Ready(keys));
        Ok(())
    }

    fn handle(&mut self, event: Event) -> Result<(), Error> {
        match event {
            Event::Pressed(id, is_down) => {
                if let Some(shortcut) = self.shortcuts.iter().find(|it| it.id == id) {
                    self.told.press(shortcut.action, is_down);
                }
            }
            Event::Changed => self.has_changed = true,
            Event::Closed => return Err(Error::Closed),
            Event::Response(..) => {}
        }
        Ok(())
    }

    /// Asks something and waits for the answer. Keys work meanwhile.
    async fn ask<B>(
        &mut self,
        method: &str,
        mut options: Options<'static>,
        body: impl FnOnce(Options<'static>) -> B,
    ) -> Result<Results, Error>
    where
        B: serde::Serialize + BusType,
    {
        self.asked += 1;
        let token = format!("veyvox{}", self.asked);
        options.insert("handle_token", Value::from(token));
        let body = body(options);
        let destination = self.owner.as_deref();
        let answer =
            self.connection
                .call_method(destination, PLACE, Some(SHORTCUTS), method, &body);
        let request: OwnedObjectPath = within(answer).await?.body().deserialize()?;

        let answered = async {
            loop {
                let session = self.session.as_ref();
                match next(&mut self.messages, self.owner.as_deref(), session).await {
                    Event::Response(path, code, results) if path == request => {
                        return if code == 0 {
                            Ok(results)
                        } else {
                            Err(Error::Denied)
                        };
                    }
                    event => self.handle(event)?,
                }
            }
        };
        timeout(CHOICE, answered).await.map_err(|_| Error::Slow)?
    }
}

/// Tells the desktop which app this is, so that it knows its keys again. Old ones have no
/// way to be told.
async fn register(connection: &Connection, app_id: &str) -> Result<(), Error> {
    let body = (app_id, Options::new());
    let answer = connection.call_method(Some(PORTAL), PLACE, Some(REGISTRY), "Register", &body);
    match within(answer).await {
        Err(Error::Bus(zbus::Error::MethodError(name, ..)))
            if matches!(
                name.as_str(),
                "org.freedesktop.DBus.Error.UnknownMethod"
                    | "org.freedesktop.DBus.Error.UnknownInterface"
            ) =>
        {
            Ok(())
        }
        answer => answer.map(drop),
    }
}

/// Starts the portal if it does not run, listens to it, and says which program it is.
async fn find(connection: &Connection) -> Result<String, Error> {
    let bus = DBusProxy::new(connection).await?;
    let from_portal = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(PORTAL)?
        .build();
    bus.add_match_rule(from_portal).await?;
    let gone = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(BUS)?
        .member("NameOwnerChanged")?
        .add_arg(PORTAL)?
        .build();
    bus.add_match_rule(gone).await?;
    let name = WellKnownName::try_from(PORTAL).map_err(zbus::Error::from)?;
    bus.start_service_by_name(name.clone(), 0).await?;
    let owner = bus.get_name_owner(BusName::from(name)).await?;
    Ok(owner.to_string())
}

/// Waits for an answer, but not forever.
async fn within<T, E: Into<Error>>(answer: impl Future<Output = Result<T, E>>) -> Result<T, Error> {
    match timeout(ANSWER, answer).await {
        Ok(answer) => answer.map_err(Into::into),
        Err(_) => Err(Error::Slow),
    }
}

/// The next thing that the portal says. It is safe to stop waiting for it.
async fn next(
    messages: &mut MessageStream,
    owner: Option<&str>,
    session: Option<&OwnedObjectPath>,
) -> Event {
    loop {
        // Without the bus nobody says when a key goes up.
        let Some(Ok(message)) = messages.next().await else {
            return Event::Closed;
        };
        if let Some(event) = event(&message, owner, session) {
            return event;
        }
    }
}

fn event(
    message: &Message,
    owner: Option<&str>,
    session: Option<&OwnedObjectPath>,
) -> Option<Event> {
    let header = message.header();
    if header.message_type() != Type::Signal {
        return None;
    }
    let sender = header.sender().map(zbus::names::UniqueName::as_str);
    let interface = header.interface().map(InterfaceName::as_str);
    let member = header.member().map(MemberName::as_str)?;
    let body = message.body();
    if member == "NameOwnerChanged" && (sender == Some(BUS)) {
        let (_, old, _): (String, String, String) = body.deserialize().ok()?;
        return (Some(old.as_str()) == owner).then_some(Event::Closed);
    }
    if owner.is_some() && sender != owner {
        return None;
    }

    match (interface?, member) {
        (REQUEST, "Response") => {
            let (code, results) = body.deserialize().ok()?;
            let path = header.path()?.to_owned().into();
            Some(Event::Response(path, code, results))
        }
        (SESSION, "Closed") => (header.path() == session.map(|it| &**it)).then_some(Event::Closed),
        (SHORTCUTS, "ShortcutsChanged") => Some(Event::Changed),
        (SHORTCUTS, "Activated" | "Deactivated") => {
            let (from, id, _, _): (ObjectPath<'_>, String, u64, Results) =
                body.deserialize().ok()?;
            let is_own = session.is_some_and(|it| **it == from);
            is_own.then(|| Event::Pressed(id, member == "Activated"))
        }
        _ => None,
    }
}

fn result<T>(mut results: Results, name: &'static str) -> Result<T, Error>
where
    T: TryFrom<OwnedValue>,
{
    let value = results.remove(name).ok_or(Error::Incomplete(name))?;
    T::try_from(value).map_err(|_| Error::Incomplete(name))
}

#[cfg(test)]
mod tests;
