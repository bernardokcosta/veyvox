#![expect(
    clippy::used_underscore_binding,
    reason = "the macro for methods that are called through D-Bus names all of them"
)]

use std::{collections::VecDeque, time::Duration};

use std::os::unix::net::UnixStream;

use tokio::{sync::mpsc, time::timeout};
use zbus::{connection::Builder, interface};

use super::*;

const LONG: Duration = Duration::from_secs(5);
const OWN: &str = "/org/freedesktop/portal/desktop/session/1/veyvox";

/// A desktop where somebody chose keys already.
struct Desktop {
    /// The answer to `BindShortcuts`.
    code: u32,
    /// What is chosen, for each time that it is asked.
    chosen: VecDeque<Vec<(&'static str, &'static str)>>,
    bound: mpsc::UnboundedSender<Vec<(String, String)>>,
}

impl Desktop {
    /// Answers before the call returns, as a portal may.
    async fn answer(
        connection: &Connection,
        options: &Results,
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

    fn chosen(&mut self) -> Options<'static> {
        let chosen = self.chosen.pop_front().unwrap_or_default();
        let chosen: Vec<(&str, Options<'_>)> = chosen
            .into_iter()
            .map(|(id, keys)| {
                (
                    id,
                    HashMap::from([("trigger_description", Variant::from(keys))]),
                )
            })
            .collect();
        HashMap::from([("shortcuts", Variant::from(chosen))])
    }
}

#[interface(name = "org.freedesktop.portal.GlobalShortcuts")]
impl Desktop {
    async fn create_session(
        &self,
        #[zbus(connection)] connection: &Connection,
        options: Results,
    ) -> OwnedObjectPath {
        let results = HashMap::from([("session_handle", Variant::from(OWN))]);
        Self::answer(connection, &options, 0, results).await
    }

    async fn bind_shortcuts(
        &mut self,
        #[zbus(connection)] connection: &Connection,
        session: OwnedObjectPath,
        shortcuts: Vec<(String, Results)>,
        _parent: String,
        options: Results,
    ) -> OwnedObjectPath {
        assert_eq!(session.as_str(), OWN);
        let bound = shortcuts.into_iter().map(|(id, mut about)| {
            let description = about.remove("description").unwrap();
            (id, String::try_from(description).unwrap())
        });
        self.bound.send(bound.collect()).unwrap();
        let chosen = self.chosen();
        Self::answer(connection, &options, self.code, chosen).await
    }

    async fn list_shortcuts(
        &mut self,
        #[zbus(connection)] connection: &Connection,
        _session: OwnedObjectPath,
        options: Results,
    ) -> OwnedObjectPath {
        let chosen = self.chosen();
        Self::answer(connection, &options, 0, chosen).await
    }
}

struct Scene {
    portal: Portal<char>,
    desktop: Connection,
    news: mpsc::UnboundedReceiver<News<char>>,
    bound: mpsc::UnboundedReceiver<Vec<(String, String)>>,
}

impl Scene {
    async fn new(code: u32, chosen: Vec<Vec<(&'static str, &'static str)>>) -> Self {
        let (own, other) = UnixStream::pair().unwrap();
        let (tell_bound, bound) = mpsc::unbounded_channel();
        let desktop = Desktop {
            code,
            chosen: chosen.into(),
            bound: tell_bound,
        };
        let desktop = async {
            let guid = zbus::Guid::generate();
            let builder = Builder::unix_stream(other).server(guid).p2p();
            let builder = builder.serve_at(PLACE, desktop);
            builder.build().await.unwrap()
        };
        let own = async { Builder::unix_stream(own).p2p().build().await.unwrap() };
        let (desktop, own) = tokio::join!(desktop, own);

        let (tell, news) = mpsc::unbounded_channel();
        let shortcut = |action, id| Shortcut {
            action,
            id,
            description: format!("What {action} is"),
        };
        let shortcuts = vec![shortcut('m', "toggleMute"), shortcut('p', "pushToTalk")];
        let tell = move |it| {
            let _ = tell.send(it);
        };
        let portal = Portal::start(shortcuts, tell, async { Ok(own) });
        Self {
            portal,
            desktop,
            news,
            bound,
        }
    }

    async fn next(&mut self) -> News<char> {
        timeout(LONG, self.news.recv()).await.unwrap().unwrap()
    }

    async fn signal(&self, member: &str, session: &str, id: &str) {
        let session = ObjectPath::try_from(session).unwrap();
        let body = (session, id, 0_u64, Options::new());
        self.desktop
            .emit_signal(None::<&str>, PLACE, SHORTCUTS, member, &body)
            .await
            .unwrap();
    }
}

fn ready(keys: &[(char, &str)]) -> News<char> {
    let keys = keys.iter().map(|(it, keys)| (*it, (*keys).to_owned()));
    News::Ready(keys.collect())
}

const fn press(action: char, is_down: bool) -> News<char> {
    News::Press(Press { action, is_down })
}

#[tokio::test]
async fn keys_of_the_desktop_begin_and_end_something() {
    let mut scene = Scene::new(0, vec![vec![("pushToTalk", "Super+V"), ("other", "X")]]).await;
    assert_eq!(scene.next().await, News::Pending);
    assert_eq!(scene.next().await, ready(&[('p', "Super+V")]));
    let bound = scene.bound.recv().await.unwrap();
    assert_eq!(bound[0], ("toggleMute".into(), "What m is".into()));
    assert_eq!(bound.len(), 2);

    scene.signal("Activated", "/not/ours", "toggleMute").await;
    scene.signal("Activated", OWN, "unknown").await;
    scene.signal("Activated", OWN, "pushToTalk").await;
    scene.signal("Activated", OWN, "pushToTalk").await;
    scene.signal("Deactivated", OWN, "pushToTalk").await;

    assert_eq!(scene.next().await, press('p', true));
    assert_eq!(scene.next().await, press('p', false));
}

#[tokio::test]
async fn a_key_that_somebody_changes_is_let_go() {
    let chosen = vec![vec![("pushToTalk", "V")], vec![("pushToTalk", "B")]];
    let mut scene = Scene::new(0, chosen).await;
    assert_eq!(scene.next().await, News::Pending);
    assert_eq!(scene.next().await, ready(&[('p', "V")]));
    scene.signal("Activated", OWN, "pushToTalk").await;
    assert_eq!(scene.next().await, press('p', true));

    scene.portal.refresh();

    assert_eq!(scene.next().await, press('p', false));
    assert_eq!(scene.next().await, ready(&[('p', "B")]));
}

#[tokio::test]
async fn who_allows_nothing_gets_no_keys() {
    let mut scene = Scene::new(1, Vec::new()).await;

    assert_eq!(scene.next().await, News::Pending);
    assert_eq!(scene.next().await, News::Unavailable);
}

#[tokio::test]
async fn everything_ends_when_the_desktop_ends_it() {
    let mut scene = Scene::new(0, vec![vec![("pushToTalk", "V")]]).await;
    assert_eq!(scene.next().await, News::Pending);
    assert_eq!(scene.next().await, ready(&[('p', "V")]));
    scene.signal("Activated", OWN, "pushToTalk").await;
    assert_eq!(scene.next().await, press('p', true));

    scene
        .desktop
        .emit_signal(None::<&str>, OWN, SESSION, "Closed", &())
        .await
        .unwrap();

    assert_eq!(scene.next().await, press('p', false));
    assert_eq!(scene.next().await, News::Unavailable);
}

#[tokio::test]
async fn everything_ends_when_nobody_wants_keys_any_more() {
    let mut scene = Scene::new(0, vec![vec![("pushToTalk", "V")]]).await;
    assert_eq!(scene.next().await, News::Pending);
    assert_eq!(scene.next().await, ready(&[('p', "V")]));
    scene.signal("Activated", OWN, "pushToTalk").await;
    assert_eq!(scene.next().await, press('p', true));

    drop(scene.portal);

    assert_eq!(scene.news.recv().await, Some(press('p', false)));
}
