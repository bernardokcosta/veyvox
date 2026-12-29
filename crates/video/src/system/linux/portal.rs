//! Asks the person which screen or window may be seen, through the desktop.
//!
//! `org.freedesktop.portal.ScreenCast` shows a window of the system. What comes back is a
//! connection to `PipeWire` that can do nothing but take the pictures of what was chosen.

use std::{
    collections::HashMap,
    os::fd::OwnedFd,
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
};

use zbus::{
    MatchRule,
    blocking::{Connection, MessageIterator, Proxy, fdo::DBusProxy},
    message::Type,
    names::{InterfaceName, MemberName},
    zvariant::{self, OwnedObjectPath, OwnedValue, Value},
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

type Options<'a> = HashMap<&'a str, Value<'a>>;
type Results = HashMap<String, OwnedValue>;

/// An answer of the portal, which comes later than the call returns.
#[derive(Debug)]
struct Response {
    request: OwnedObjectPath,
    code: u32,
    results: Results,
}

/// What somebody chose to show. The system ends it when this is dropped.
#[derive(Debug)]
pub(super) struct Shown(Option<Connection>);

/// Where pictures are: a connection to `PipeWire`, and a number there.
type Place = (OwnedFd, u32);

/// Asks, and waits until somebody chose. `work` hears when it is over later on.
///
/// # Errors
///
/// `Cancelled` if nobody chose anything, `Missing` if there is no portal.
pub(super) fn ask(work: &Arc<Work>) -> Result<(Shown, Place), Problem> {
    let connection = Connection::session().map_err(|error| {
        tracing::warn!(%error, "there is no session of a desktop");
        Problem::Missing
    })?;
    ask_through(&connection, work)
}

fn ask_through(connection: &Connection, work: &Arc<Work>) -> Result<(Shown, Place), Problem> {
    let responses = listen(connection, work).map_err(|error| problem(&error))?;
    let shown = Shown(Some(connection.clone()));
    let mut talk = Talk {
        connection,
        responses,
        asked: 0,
    };
    let place = talk.choose()?;
    Ok((shown, place))
}

impl Drop for Shown {
    fn drop(&mut self) {
        // The portal ends what belongs to a connection together with it, and so does the
        // thread that listens to it.
        if let Some(connection) = self.0.take()
            && let Err(error) = connection.close()
        {
            tracing::debug!(%error, "the connection to the desktop stays");
        }
    }
}

/// Passes on what the portal says by itself, on a thread that ends with the connection.
fn listen(connection: &Connection, work: &Arc<Work>) -> zbus::Result<Receiver<Response>> {
    let rule = |interface: &'static str, member: &'static str| {
        Ok::<_, zbus::Error>(
            MatchRule::builder()
                .msg_type(Type::Signal)
                .interface(interface)?
                .member(member)?
                .build(),
        )
    };
    let bus = connection
        .is_bus()
        .then(|| DBusProxy::new(connection))
        .transpose()?;
    if let Some(bus) = &bus {
        bus.add_match_rule(rule(REQUEST, "Response")?)?;
        bus.add_match_rule(rule(SESSION, "Closed")?)?;
        let owner = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender("org.freedesktop.DBus")?
            .member("NameOwnerChanged")?
            .add_arg(PORTAL)?
            .build();
        bus.add_match_rule(owner)?;
    }

    let (tell, told) = channel();
    let messages = MessageIterator::from(connection);
    let work = Arc::clone(work);
    let listener = thread::Builder::new().name("portal".into());
    listener.spawn(move || hear(messages, &tell, &work))?;
    Ok(told)
}

fn hear(messages: MessageIterator, tell: &Sender<Response>, work: &Work) {
    for message in messages.map_while(Result::ok) {
        let header = message.header();
        if header.message_type() != Type::Signal {
            continue;
        }
        let member = header.member().map(MemberName::as_str);
        match (header.interface().map(InterfaceName::as_str), member) {
            (Some(REQUEST), Some("Response")) => {
                let response = header.path().and_then(|path| {
                    let (code, results) = message.body().deserialize().ok()?;
                    Some(Response {
                        request: path.to_owned().into(),
                        code,
                        results,
                    })
                });
                // Nobody waits any more once something was chosen.
                response.map(|response| tell.send(response));
            }
            // It was ended in the settings of the system.
            (Some(SESSION), Some("Closed")) => break,
            // The portal itself is gone. It also has no owner before it is first asked.
            (_, Some("NameOwnerChanged")) => {
                let owners = message.body().deserialize::<(String, String, String)>();
                if owners.is_ok_and(|(_, old, _)| !old.is_empty()) {
                    break;
                }
            }
            _ => {}
        }
    }
    work.has_closed();
}

fn problem(error: &zbus::Error) -> Problem {
    let problem = match error {
        zbus::Error::MethodError(name, ..) => match name.as_str() {
            "org.freedesktop.DBus.Error.ServiceUnknown"
            | "org.freedesktop.DBus.Error.UnknownMethod"
            | "org.freedesktop.DBus.Error.UnknownObject"
            | "org.freedesktop.DBus.Error.UnknownInterface" => Problem::Missing,
            "org.freedesktop.portal.Error.Cancelled" => Problem::Cancelled,
            "org.freedesktop.portal.Error.NotAllowed"
            | "org.freedesktop.DBus.Error.AccessDenied" => Problem::Denied,
            _ => Problem::Failed,
        },
        _ => Problem::Failed,
    };
    tracing::warn!(%error, ?problem, "the desktop does not show a screen");
    problem
}

/// What is said to the portal until something was chosen.
struct Talk<'a> {
    connection: &'a Connection,
    responses: Receiver<Response>,
    asked: u32,
}

impl Talk<'_> {
    fn choose(&mut self) -> Result<Place, Problem> {
        let portal = Proxy::new(self.connection, PORTAL, PLACE, SCREEN_CAST);
        let portal = portal.map_err(|error| problem(&error))?;
        // A portal refuses to be asked for what it does not know.
        let known = |name: &str| portal.get_property::<u32>(name).unwrap_or_default();
        let types = SCREENS_AND_WINDOWS & known("AvailableSourceTypes").max(SCREENS);
        let cursors = known("AvailableCursorModes");

        let options = HashMap::from([("session_handle_token", Value::from("veyvox"))]);
        let results = self.ask(options, |options| portal.call("CreateSession", &(options,)))?;
        let session: String = result(&results, "session_handle")?;
        let session = zvariant::ObjectPath::try_from(session).map_err(|error| {
            tracing::warn!(%error, "the portal gives no session");
            Problem::Failed
        })?;

        let mut options = HashMap::from([
            ("types", Value::from(types)),
            ("multiple", Value::from(false)),
        ]);
        if cursors & WITH_CURSOR != 0 {
            options.insert("cursor_mode", Value::from(WITH_CURSOR));
        }
        self.ask(options, |options| {
            portal.call("SelectSources", &(&session, options))
        })?;
        // The window that this one belongs to is only known to who shows it.
        let results = self.ask(HashMap::new(), |options| {
            portal.call("Start", &(&session, "", options))
        })?;
        let streams: Vec<(u32, Results)> = result(&results, "streams")?;
        let (node, _) = streams.first().ok_or(Problem::Missing)?;

        let remote: zvariant::OwnedFd = portal
            .call("OpenPipeWireRemote", &(&session, Options::new()))
            .map_err(|error| problem(&error))?;
        Ok((remote.into(), *node))
    }

    /// Asks something and waits for the answer, as long as somebody needs for it.
    fn ask<'o>(
        &mut self,
        mut options: Options<'o>,
        call: impl FnOnce(&Options<'o>) -> zbus::Result<OwnedObjectPath>,
    ) -> Result<Results, Problem> {
        self.asked += 1;
        let token = format!("veyvox{}", self.asked);
        options.insert("handle_token", Value::from(token));
        let request = call(&options).map_err(|error| problem(&error))?;
        let mut responses = self.responses.iter();
        let answer = responses.find(|response| response.request == request);
        // It ends without one if the portal does.
        let answer = answer.ok_or(Problem::Missing)?;
        match answer.code {
            0 => Ok(answer.results),
            1 => Err(Problem::Cancelled),
            code => {
                tracing::warn!(code, "the desktop does not show a screen");
                Err(Problem::Failed)
            }
        }
    }
}

fn result<T>(results: &Results, name: &str) -> Result<T, Problem>
where
    T: TryFrom<OwnedValue>,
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
        sync::LazyLock,
        time::{Duration, Instant},
    };

    use tokio::{net::UnixStream, runtime::Runtime};
    use zbus::{blocking::connection::Builder, fdo::ObjectManager, interface};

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
        asked: Sender<HashMap<String, OwnedValue>>,
    }

    impl Desktop {
        /// Answers before the call returns, as a portal may.
        async fn answer(
            connection: &zbus::Connection,
            options: &HashMap<String, OwnedValue>,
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
            #[zbus(connection)] connection: &zbus::Connection,
            options: HashMap<String, OwnedValue>,
        ) -> OwnedObjectPath {
            let results = HashMap::from([("session_handle", Value::from(OWN_SESSION))]);
            Self::answer(connection, &options, 0, results).await
        }

        async fn select_sources(
            &self,
            #[zbus(connection)] connection: &zbus::Connection,
            session: OwnedObjectPath,
            options: HashMap<String, OwnedValue>,
        ) -> OwnedObjectPath {
            assert_eq!(session.as_str(), OWN_SESSION);
            let request = Self::answer(connection, &options, 0, HashMap::new()).await;
            self.asked.send(options).unwrap();
            request
        }

        async fn start(
            &self,
            #[zbus(connection)] connection: &zbus::Connection,
            session: OwnedObjectPath,
            parent: String,
            options: HashMap<String, OwnedValue>,
        ) -> OwnedObjectPath {
            assert_eq!((session.as_str(), parent.as_str()), (OWN_SESSION, ""));
            let about = HashMap::from([("source_type", Value::from(1_u32))]);
            let streams = Value::from(vec![(42_u32, about)]);
            let results = HashMap::from([("streams", streams)]);
            Self::answer(connection, &options, self.code, results).await
        }

        #[zbus(name = "OpenPipeWireRemote")]
        fn open_pipe_wire_remote(
            &self,
            session: OwnedObjectPath,
            options: HashMap<String, OwnedValue>,
        ) -> zvariant::OwnedFd {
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

    /// Both ends of a connection to a desktop, which has a portal or not.
    fn connected(desktop: Option<Desktop>) -> (Connection, Connection) {
        static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| Runtime::new().unwrap());
        let _inside = RUNTIME.enter();
        let (own, other) = UnixStream::pair().unwrap();
        let other = thread::spawn(move || {
            let guid = zbus::Guid::generate();
            let builder = Builder::unix_stream(other).server(guid).unwrap().p2p();
            let builder = match desktop {
                Some(desktop) => builder.serve_at(PLACE, desktop).unwrap(),
                // Something that answers, but knows nothing of screens.
                None => builder.serve_at("/", ObjectManager).unwrap(),
            };
            builder.build().unwrap()
        });
        let own = Builder::unix_stream(own).p2p().build().unwrap();
        (own, other.join().unwrap())
    }

    type Asked = Receiver<HashMap<String, OwnedValue>>;

    fn desktop(code: u32) -> (Connection, Connection, Asked) {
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
            tell.send(ask_through(&own, work)?).unwrap();
            Ok(())
        });

        let (_shown, (remote, node)) = told.recv_timeout(LONG).unwrap();
        assert_eq!(node, 42);
        let (mut remote, mut text) = (File::from(remote), String::new());
        remote.rewind().unwrap();
        remote.read_to_string(&mut text).unwrap();
        assert_eq!(text, "pictures");

        let options = options.recv_timeout(LONG).unwrap();
        assert_eq!(options["types"], Value::from(3_u32).try_into().unwrap());
        assert_eq!(
            options["cursor_mode"],
            Value::from(2_u32).try_into().unwrap()
        );
        drop(worker);
    }

    #[test]
    fn who_chooses_nothing_denies_it() {
        let (own, _desktop, _options) = desktop(1);
        let (worker, _) = capturing(move |work, _| ask_through(&own, work).map(drop));

        assert_eq!(worker.err(), Some(Problem::Cancelled));
    }

    #[test]
    fn a_desktop_without_a_portal_shows_nothing() {
        let (own, _desktop) = connected(None);
        let (worker, _) = capturing(move |work, _| ask_through(&own, work).map(drop));

        assert_eq!(worker.err(), Some(Problem::Missing));
    }

    #[test]
    fn it_is_over_when_the_system_ends_it() {
        let (own, desktop, _options) = desktop(0);
        let (_worker, ended) = capturing(move |work, opened| {
            let _shown = ask_through(&own, work)?;
            opened();
            match work.wait(Instant::now() + LONG) {
                Wake::Closed => Err(Problem::Missing),
                _ => Err(Problem::Failed),
            }
        });
        desktop
            .emit_signal(None::<&str>, OWN_SESSION, SESSION, "Closed", &())
            .unwrap();

        assert_eq!(ended.recv_timeout(LONG), Ok(Problem::Missing));
    }
}
