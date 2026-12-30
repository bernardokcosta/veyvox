//! Asks the person which screen or window may be seen, through the desktop.
//!
//! `org.freedesktop.portal.ScreenCast` shows a window of the system. What comes back is a
//! connection to `PipeWire` that can do nothing but take the pictures of what was chosen.

use std::{
    collections::HashMap,
    os::fd::OwnedFd,
    sync::{Arc, mpsc::channel},
    thread,
};

use futures_util::StreamExt as _;
use serde::Serialize;
use tokio::sync::oneshot;
use zbus::{
    Connection, DynamicType, MatchRule, Message, MessageStream, OwnedObjectPath, OwnedVariant,
    Proxy, Variant,
    fdo::{self, DBusProxy},
    message::Type,
    names::{InterfaceName, MemberName},
};

use crate::{Problem, worker::Work};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PLACE: &str = "/org/freedesktop/portal/desktop";
const SCREEN_CAST: &str = "org.freedesktop.portal.ScreenCast";
const REQUEST: &str = "org.freedesktop.portal.Request";
const SESSION: &str = "org.freedesktop.portal.Session";

/// Screens and windows, as the portal counts them.
const SCREENS: u32 = 1;
const SCREENS_AND_WINDOWS: u32 = SCREENS | 2;
/// The pointer is part of the pictures.
const WITH_CURSOR: u32 = 2;

type Options<'a> = HashMap<&'a str, Variant<'a>>;
type Results = HashMap<String, OwnedVariant>;

/// What the portal says by itself.
enum Event {
    /// An answer, which comes later than the call returns.
    Response(OwnedObjectPath, u32, Results),
    /// It was ended in the settings of the system, or the portal itself is gone.
    Closed,
}

/// What somebody chose to show. The system ends it when this is dropped.
#[derive(Debug)]
pub(super) struct Shown {
    /// Whoever talks to the portal hears that this is gone.
    _wanted: oneshot::Sender<()>,
}

/// Where pictures are: a connection to `PipeWire`, and a number there.
type Place = (OwnedFd, u32);

/// Asks, and waits until somebody chose. `work` hears when it is over later on.
///
/// # Errors
///
/// `Cancelled` if nobody chose anything, `Missing` if there is no portal.
pub(super) fn ask(work: &Arc<Work>) -> Result<(Shown, Place), Problem> {
    ask_through(Connection::session(), work)
}

/// Talks on a thread of its own, which ends together with the connection.
fn ask_through(
    connection: impl Future<Output = zbus::Result<Connection>> + Send + 'static,
    work: &Arc<Work>,
) -> Result<(Shown, Place), Problem> {
    let (tell, told) = channel();
    let (wanted, unwanted) = oneshot::channel();
    let work = Arc::clone(work);
    let talk = async move {
        let connection = match connection.await {
            Ok(connection) => connection,
            Err(error) => {
                tracing::warn!(%error, "there is no session of a desktop");
                let _ = tell.send(Err(Problem::Missing));
                return;
            }
        };
        let mut talk = match Talk::new(&connection).await {
            Ok(talk) => talk,
            Err(error) => {
                let _ = tell.send(Err(problem(&error)));
                return;
            }
        };
        let place = talk.choose().await;
        let is_shown = place.is_ok();
        let _ = tell.send(place);
        if is_shown {
            tokio::select! {
                () = talk.end() => work.has_closed(),
                _ = unwanted => {}
            }
        }
        // The portal ends what belongs to a connection together with it.
        if let Err(error) = connection.close().await {
            tracing::debug!(%error, "the connection to the desktop stays");
        }
    };
    let thread = thread::Builder::new().name("portal".into());
    let thread = thread.spawn(move || zbus::block_on(talk));
    thread.map_err(|error| {
        tracing::warn!(%error, "nobody can talk to the desktop");
        Problem::Failed
    })?;
    let place = told.recv().unwrap_or(Err(Problem::Failed))?;
    Ok((Shown { _wanted: wanted }, place))
}

/// Has the bus pass on what the portal says.
async fn listen(connection: &Connection) -> zbus::Result<()> {
    if !connection.is_bus() {
        return Ok(());
    }
    let bus = DBusProxy::new(connection).await?;
    for (interface, member) in [(REQUEST, "Response"), (SESSION, "Closed")] {
        let rule = MatchRule::builder()
            .msg_type(Type::Signal)
            .interface(interface)
            .member(member)
            .build()?;
        bus.add_match_rule(rule).await?;
    }
    let owner = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender("org.freedesktop.DBus")
        .member("NameOwnerChanged")
        .add_arg(PORTAL)
        .build()?;
    Ok(bus.add_match_rule(owner).await?)
}

fn event(message: &Message) -> Option<Event> {
    let header = message.header();
    if header.message_type() != Type::Signal {
        return None;
    }
    let member = header.member().map(MemberName::as_str);
    match (header.interface().map(InterfaceName::as_str), member) {
        (Some(REQUEST), Some("Response")) => {
            let request = header.path()?.to_owned().into();
            let (code, results) = message.body().deserialize().ok()?;
            Some(Event::Response(request, code, results))
        }
        (Some(SESSION), Some("Closed")) => Some(Event::Closed),
        // It also has no owner before it is first asked.
        (_, Some("NameOwnerChanged")) => {
            let (_, old, _): (String, String, String) = message.body().deserialize().ok()?;
            (!old.is_empty()).then_some(Event::Closed)
        }
        _ => None,
    }
}

fn problem(error: &zbus::Error) -> Problem {
    let problem = match error {
        zbus::Error::FDO(error) => match **error {
            fdo::Error::ServiceUnknown(_)
            | fdo::Error::UnknownMethod(_)
            | fdo::Error::UnknownObject(_)
            | fdo::Error::UnknownInterface(_) => Problem::Missing,
            fdo::Error::AccessDenied(_) => Problem::Denied,
            _ => Problem::Failed,
        },
        zbus::Error::MethodError(name, ..) => match name.as_str() {
            "org.freedesktop.portal.Error.Cancelled" => Problem::Cancelled,
            "org.freedesktop.portal.Error.NotAllowed" => Problem::Denied,
            _ => Problem::Failed,
        },
        _ => Problem::Failed,
    };
    tracing::warn!(%error, ?problem, "the desktop does not show a screen");
    problem
}

/// What is said to the portal, and by it.
struct Talk<'a> {
    portal: Proxy<'a>,
    messages: MessageStream,
    asked: u32,
}

impl<'a> Talk<'a> {
    async fn new(connection: &'a Connection) -> zbus::Result<Self> {
        // Before anything is asked: an answer can be there at once.
        let messages = MessageStream::from(connection);
        listen(connection).await?;
        Ok(Self {
            portal: Proxy::new(connection, PORTAL, PLACE, SCREEN_CAST).await?,
            messages,
            asked: 0,
        })
    }

    async fn choose(&mut self) -> Result<Place, Problem> {
        // A portal refuses to be asked for what it does not know.
        let types = self.number("AvailableSourceTypes").await.max(SCREENS);
        let types = SCREENS_AND_WINDOWS & types;
        let cursors = self.number("AvailableCursorModes").await;

        let options = HashMap::from([("session_handle_token", Variant::from("veyvox"))]);
        let results = self
            .ask("CreateSession", options, |options| (options,))
            .await?;
        let session: String = result(&results, "session_handle")?;
        let session = OwnedObjectPath::try_from(session).map_err(|error| {
            tracing::warn!(%error, "the portal gives no session");
            Problem::Failed
        })?;

        let mut options = HashMap::from([
            ("types", Variant::from(types)),
            ("multiple", Variant::from(false)),
        ]);
        if cursors & WITH_CURSOR != 0 {
            options.insert("cursor_mode", Variant::from(WITH_CURSOR));
        }
        self.ask("SelectSources", options, |options| (&session, options))
            .await?;
        // The window that this one belongs to is only known to who shows it.
        let results = self
            .ask("Start", HashMap::new(), |options| (&session, "", options))
            .await?;
        let streams: Vec<(u32, Results)> = result(&results, "streams")?;
        let (node, _) = streams.first().ok_or(Problem::Missing)?;

        let body = (&session, Options::new());
        let remote = self.portal.call("OpenPipeWireRemote", &body);
        let remote: zbus::OwnedFd = remote.await.map_err(|error| problem(&error))?;
        Ok((remote.into(), *node))
    }

    async fn number(&self, name: &str) -> u32 {
        self.portal.get_property(name).await.unwrap_or_default()
    }

    /// Asks something and waits for the answer, as long as somebody needs for it.
    async fn ask<B: Serialize + DynamicType>(
        &mut self,
        method: &str,
        mut options: Options<'static>,
        body: impl FnOnce(Options<'static>) -> B,
    ) -> Result<Results, Problem> {
        self.asked += 1;
        let token = format!("veyvox{}", self.asked);
        options.insert("handle_token", Variant::from(token));
        let body = body(options);
        let request: zbus::Result<OwnedObjectPath> = self.portal.call(method, &body).await;
        let request = request.map_err(|error| problem(&error))?;
        loop {
            match self.next().await {
                Event::Response(path, 0, results) if path == request => return Ok(results),
                Event::Response(path, 1, _) if path == request => return Err(Problem::Cancelled),
                Event::Response(path, code, _) if path == request => {
                    tracing::warn!(code, "the desktop does not show a screen");
                    return Err(Problem::Failed);
                }
                Event::Response(..) => {}
                // There is no answer without the portal.
                Event::Closed => return Err(Problem::Missing),
            }
        }
    }

    /// Waits until the desktop does not show anything any more.
    async fn end(&mut self) {
        while let Event::Response(..) = self.next().await {}
    }

    async fn next(&mut self) -> Event {
        loop {
            let Some(Ok(message)) = self.messages.next().await else {
                return Event::Closed;
            };
            if let Some(event) = event(&message) {
                return event;
            }
        }
    }
}

fn result<T>(results: &Results, name: &str) -> Result<T, Problem>
where
    T: TryFrom<OwnedVariant>,
{
    let value = results.get(name).and_then(|value| value.try_clone().ok());
    let value = value.and_then(|value| T::try_from(value).ok());
    value.ok_or_else(|| {
        tracing::warn!(name, "the portal leaves something out");
        Problem::Failed
    })
}

#[cfg(test)]
mod tests {
    use std::{
        fs::File,
        io::{Read as _, Seek as _, Write as _},
        os::unix::net::UnixStream,
        sync::{
            LazyLock,
            mpsc::{Receiver, Sender},
        },
        time::{Duration, Instant},
    };

    use tokio::{runtime::Runtime, task::JoinHandle};
    use zbus::{connection::Builder, fdo::ObjectManager, interface};

    use super::*;
    use crate::{
        Plan,
        worker::{Wake, Worker},
    };

    const LONG: Duration = Duration::from_secs(5);
    const OWN_SESSION: &str = "/org/freedesktop/portal/desktop/session/1/veyvox";

    /// A desktop on which somebody always does the same.
    struct Desktop {
        /// The answer to the last question.
        code: u32,
        /// What was asked for.
        asked: Sender<HashMap<String, OwnedVariant>>,
    }

    impl Desktop {
        /// Answers before the call returns, as a portal may.
        async fn answer(
            connection: &Connection,
            options: &HashMap<String, OwnedVariant>,
            code: u32,
            results: Options<'_>,
        ) -> OwnedObjectPath {
            let token: &str = options["handle_token"].downcast_ref().unwrap();
            let request = format!("/org/freedesktop/portal/desktop/request/1/{token}");
            let body = (code, results);
            connection
                .emit_signal(None::<&str>, request.as_str(), REQUEST, "Response", &body)
                .await
                .unwrap();
            request.try_into().unwrap()
        }
    }

    #[expect(
        clippy::needless_pass_by_value,
        clippy::unused_self,
        reason = "methods that are called through D-Bus look like this"
    )]
    #[interface(name = "org.freedesktop.portal.ScreenCast")]
    impl Desktop {
        async fn create_session(
            &self,
            #[zbus(connection)] connection: &Connection,
            options: HashMap<String, OwnedVariant>,
        ) -> OwnedObjectPath {
            let results = HashMap::from([("session_handle", Variant::from(OWN_SESSION))]);
            Self::answer(connection, &options, 0, results).await
        }

        async fn select_sources(
            &self,
            #[zbus(connection)] connection: &Connection,
            session: OwnedObjectPath,
            options: HashMap<String, OwnedVariant>,
        ) -> OwnedObjectPath {
            assert_eq!(session.as_str(), OWN_SESSION);
            let request = Self::answer(connection, &options, 0, HashMap::new()).await;
            self.asked.send(options).unwrap();
            request
        }

        async fn start(
            &self,
            #[zbus(connection)] connection: &Connection,
            session: OwnedObjectPath,
            parent: String,
            options: HashMap<String, OwnedVariant>,
        ) -> OwnedObjectPath {
            assert_eq!((session.as_str(), parent.as_str()), (OWN_SESSION, ""));
            let about = HashMap::from([("source_type", Variant::from(1_u32))]);
            let streams = Variant::from(vec![(42_u32, about)]);
            let results = HashMap::from([("streams", streams)]);
            Self::answer(connection, &options, self.code, results).await
        }

        #[zbus(name = "OpenPipeWireRemote")]
        fn open_pipe_wire_remote(
            &self,
            session: OwnedObjectPath,
            options: HashMap<String, OwnedVariant>,
        ) -> zbus::OwnedFd {
            assert!(session.as_str() == OWN_SESSION && options.is_empty());
            let mut file = tempfile::tempfile().unwrap();
            file.write_all(b"pictures").unwrap();
            OwnedFd::from(file).into()
        }

        #[zbus(property)]
        fn available_source_types(&self) -> u32 {
            3
        }

        #[zbus(property)]
        fn available_cursor_modes(&self) -> u32 {
            3
        }
    }

    /// Where desktops are.
    static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| Runtime::new().unwrap());

    /// The end of a desktop, once somebody is connected to it.
    type Other = JoinHandle<Connection>;
    type Asked = Receiver<HashMap<String, OwnedVariant>>;

    /// Both ends of a connection to a desktop, which has a portal or not.
    fn connected(
        desktop: Option<Desktop>,
    ) -> (impl Future<Output = zbus::Result<Connection>>, Other) {
        let (own, other) = UnixStream::pair().unwrap();
        let other = RUNTIME.spawn(async move {
            let guid = zbus::Guid::generate();
            let builder = Builder::unix_stream(other).server(guid).p2p();
            let builder = match desktop {
                Some(desktop) => builder.serve_at(PLACE, desktop),
                // Something that answers, but knows nothing of screens.
                None => builder.serve_at("/", ObjectManager),
            };
            builder.build().await.unwrap()
        });
        let own = async { Builder::unix_stream(own).p2p().build().await };
        (own, other)
    }

    fn desktop(code: u32) -> (impl Future<Output = zbus::Result<Connection>>, Other, Asked) {
        let (asked, options) = channel();
        let (own, other) = connected(Some(Desktop { code, asked }));
        (own, other, options)
    }

    /// Does something on a thread that captures.
    fn capturing(
        capture: impl FnOnce(&Arc<Work>, &mut dyn FnMut()) -> Result<(), Problem> + Send + 'static,
    ) -> (Result<Worker, Problem>, Receiver<Problem>) {
        let (end, ended) = channel();
        let plan = Plan {
            most: None,
            rate: 30,
        };
        let tell = move |problem| {
            let _ = end.send(problem);
        };
        (Worker::open("test", plan, tell, capture), ended)
    }

    #[test]
    fn what_somebody_chose_comes_with_a_way_to_its_pictures() {
        let (own, _desktop, options) = desktop(0);
        let (tell, told) = channel();
        let (worker, _) = capturing(move |work, _| {
            tell.send(ask_through(own, work)?).unwrap();
            Ok(())
        });

        let (_shown, (remote, node)) = told.recv_timeout(LONG).unwrap();
        assert_eq!(node, 42);
        let (mut remote, mut text) = (File::from(remote), String::new());
        remote.rewind().unwrap();
        remote.read_to_string(&mut text).unwrap();
        assert_eq!(text, "pictures");

        let options = options.recv_timeout(LONG).unwrap();
        assert_eq!(options["types"], Variant::from(3_u32).try_into().unwrap());
        assert_eq!(
            options["cursor_mode"],
            Variant::from(2_u32).try_into().unwrap()
        );
        drop(worker);
    }

    #[test]
    fn who_chooses_nothing_denies_it() {
        let (own, _desktop, _options) = desktop(1);
        let (worker, _) = capturing(move |work, _| ask_through(own, work).map(drop));

        assert_eq!(worker.err(), Some(Problem::Cancelled));
    }

    #[test]
    fn a_desktop_without_a_portal_shows_nothing() {
        let (own, _desktop) = connected(None);
        let (worker, _) = capturing(move |work, _| ask_through(own, work).map(drop));

        assert_eq!(worker.err(), Some(Problem::Missing));
    }

    #[test]
    fn it_is_over_when_the_system_ends_it() {
        let (own, desktop, _options) = desktop(0);
        let (_worker, ended) = capturing(move |work, opened| {
            let _shown = ask_through(own, work)?;
            opened();
            match work.wait(Instant::now() + LONG) {
                Wake::Closed => Err(Problem::Missing),
                _ => Err(Problem::Failed),
            }
        });
        RUNTIME.block_on(async {
            let desktop = desktop.await.unwrap();
            let closed = desktop.emit_signal(None::<&str>, OWN_SESSION, SESSION, "Closed", &());
            closed.await.unwrap();
        });

        assert_eq!(ended.recv_timeout(LONG), Ok(Problem::Missing));
    }
}
