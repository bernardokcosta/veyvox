//! Notices through `org.freedesktop.Notifications`, which every desktop has.

use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use tokio::{sync::mpsc, task::JoinHandle};
use zbus::{Connection, export::futures_util::StreamExt as _, proxy, zvariant::Value};

use crate::{
    identity::Identity,
    notices::{Fate, Hear, Notice, Number, Permission},
};

/// More at once than anybody reads.
const WAITING: usize = 32;
/// What a click on the notice itself is called.
const CLICK: &str = "default";
/// The desktop decides how long one stays.
const AS_USUAL: i32 = -1;

pub(crate) struct Shown {
    orders: mpsc::Sender<Order>,
    is_missing: Arc<AtomicBool>,
    hear: Hear,
    task: JoinHandle<()>,
}

enum Order {
    Show(Number, Notice),
    Forget(Number),
}

impl Shown {
    pub(crate) fn new(identity: &Identity, icon: &Path, hear: Hear) -> Self {
        let (orders, waiting) = mpsc::channel(WAITING);
        let is_missing = Arc::new(AtomicBool::new(false));
        let app = App {
            name: identity.name.clone(),
            id: identity.id.clone(),
            icon: icon.to_string_lossy().into_owned(),
        };
        let task = tokio::spawn({
            let (is_missing, hear) = (Arc::clone(&is_missing), Arc::clone(&hear));
            async move {
                let result = async {
                    let connection = Connection::session().await?;
                    serve(&connection, &app, waiting, &hear).await
                };
                if let Err(error) = result.await {
                    tracing::warn!(%error, "the desktop shows no notices");
                    is_missing.store(true, Ordering::Relaxed);
                }
            }
        });
        Self {
            orders,
            is_missing,
            hear,
            task,
        }
    }

    pub(crate) fn permission(&self) -> Permission {
        if self.is_missing.load(Ordering::Relaxed) {
            Permission::Missing
        } else {
            Permission::Ready
        }
    }

    pub(crate) fn show(&self, number: Number, notice: &Notice) {
        let order = Order::Show(number, notice.clone());
        if self.orders.try_send(order).is_err() {
            (self.hear)(number, Fate::Gone);
        }
    }

    pub(crate) fn forget(&self, number: Number) {
        // If there is no room the desktop is still told something about one that nobody
        // knows any more, which does nothing.
        let _ = self.orders.try_send(Order::Forget(number));
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct App {
    name: String,
    id: String,
    icon: String,
}

#[proxy(
    interface = "org.freedesktop.Notifications",
    default_service = "org.freedesktop.Notifications",
    default_path = "/org/freedesktop/Notifications",
    gen_blocking = false
)]
trait Notifications {
    fn get_capabilities(&self) -> zbus::Result<Vec<String>>;

    #[expect(clippy::too_many_arguments, reason = "the desktop wants all of them")]
    fn notify(
        &self,
        app_name: &str,
        replaces: u32,
        icon: &str,
        summary: &str,
        body: &str,
        actions: &[&str],
        hints: HashMap<&str, Value<'_>>,
        timeout: i32,
    ) -> zbus::Result<u32>;

    #[zbus(signal)]
    fn action_invoked(&self, id: u32, action: String) -> zbus::Result<()>;

    #[zbus(signal)]
    fn notification_closed(&self, id: u32, reason: u32) -> zbus::Result<()>;
}

/// Shows notices until the app does not want any more.
async fn serve(
    connection: &Connection,
    app: &App,
    mut orders: mpsc::Receiver<Order>,
    hear: &Hear,
) -> zbus::Result<()> {
    let desktop = NotificationsProxy::new(connection).await?;
    let mut clicks = desktop.receive_action_invoked().await?;
    let mut ends = desktop.receive_notification_closed().await?;
    let abilities = desktop.get_capabilities().await?;
    let reads_markup = abilities.iter().any(|it| it == "body-markup");
    let mut shown: BTreeMap<u32, Number> = BTreeMap::new();
    loop {
        tokio::select! {
            // A click comes with an end, and has to be heard first.
            biased;
            Some(click) = clicks.next() => {
                let click = click.args()?;
                if click.action == CLICK
                    && let Some(number) = shown.remove(&click.id)
                {
                    hear(number, Fate::Clicked);
                }
            }
            Some(end) = ends.next() => {
                if let Some(number) = shown.remove(&end.args()?.id) {
                    hear(number, Fate::Gone);
                }
            }
            order = orders.recv() => match order {
                None => return Ok(()),
                Some(Order::Forget(number)) => shown.retain(|_, other| *other != number),
                Some(Order::Show(number, notice)) => {
                    match show(&desktop, app, &notice, reads_markup).await {
                        Ok(id) => {
                            shown.insert(id, number);
                        }
                        Err(error) => {
                            tracing::warn!(%error, "the desktop did not show a notice");
                            hear(number, Fate::Gone);
                        }
                    }
                }
            },
        }
    }
}

async fn show(
    desktop: &NotificationsProxy<'_>,
    app: &App,
    notice: &Notice,
    reads_markup: bool,
) -> zbus::Result<u32> {
    let text = if reads_markup {
        plain(&notice.text)
    } else {
        notice.text.clone()
    };
    let hints = HashMap::from([
        ("desktop-entry", Value::from(app.id.as_str())),
        ("category", Value::from("im.received")),
        // The app makes its own sounds.
        ("suppress-sound", Value::from(true)),
    ]);
    desktop
        .notify(
            &app.name,
            0,
            &app.icon,
            &notice.title,
            &text,
            &[CLICK, ""],
            hints,
            AS_USUAL,
        )
        .await
}

/// Nothing in a message is read as markup.
fn plain(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    #![expect(
        clippy::used_underscore_binding,
        reason = "the macro for methods that are called through D-Bus names all of them"
    )]

    use std::time::Duration;

    use tokio::{net::UnixStream, time::timeout};
    use zbus::{SignalContext, connection::Builder, interface, zvariant::OwnedValue};

    use super::*;

    const PLACE: &str = "/org/freedesktop/Notifications";
    const LONG: Duration = Duration::from_secs(5);

    struct Desktop {
        shown: mpsc::UnboundedSender<(String, String)>,
        last: u32,
    }

    #[expect(
        clippy::needless_pass_by_value,
        clippy::unused_self,
        clippy::too_many_arguments,
        reason = "methods that are called through D-Bus look like this"
    )]
    #[interface(name = "org.freedesktop.Notifications")]
    impl Desktop {
        fn get_capabilities(&self) -> Vec<String> {
            vec!["body-markup".to_owned(), "actions".to_owned()]
        }

        fn notify(
            &mut self,
            app_name: String,
            replaces: u32,
            _icon: String,
            summary: String,
            body: String,
            actions: Vec<String>,
            hints: HashMap<String, OwnedValue>,
            _timeout: i32,
        ) -> u32 {
            assert_eq!((app_name.as_str(), replaces), ("Veyvox", 0));
            assert_eq!(actions[0], CLICK);
            assert!(hints.contains_key("suppress-sound"));
            self.shown.send((summary, body)).unwrap();
            self.last += 1;
            self.last
        }

        #[zbus(signal)]
        async fn action_invoked(
            context: &SignalContext<'_>,
            id: u32,
            action: String,
        ) -> zbus::Result<()>;

        #[zbus(signal)]
        async fn notification_closed(
            context: &SignalContext<'_>,
            id: u32,
            reason: u32,
        ) -> zbus::Result<()>;
    }

    #[tokio::test]
    async fn a_click_is_heard_once_and_an_end_too() {
        let (own, other) = UnixStream::pair().unwrap();
        let (tell, mut seen) = mpsc::unbounded_channel();
        let desktop = async {
            let guid = zbus::Guid::generate();
            let builder = Builder::unix_stream(other).server(guid).unwrap().p2p();
            let desktop = Desktop {
                shown: tell,
                last: 6,
            };
            let builder = builder.serve_at(PLACE, desktop).unwrap();
            builder.build().await.unwrap()
        };
        let own = async { Builder::unix_stream(own).p2p().build().await.unwrap() };
        let (desktop, own) = tokio::join!(desktop, own);
        let (orders, waiting) = mpsc::channel(4);
        let (tell, mut heard) = mpsc::unbounded_channel();
        let hear: Hear = Arc::new(move |number, fate| tell.send((number, fate)).unwrap());
        tokio::spawn(async move {
            let app = App {
                name: "Veyvox".to_owned(),
                id: String::new(),
                icon: String::new(),
            };
            serve(&own, &app, waiting, &hear).await
        });
        for number in [1, 2] {
            let notice = Notice {
                title: "Alice <3".to_owned(),
                text: "a <b> & c".to_owned(),
            };
            orders.send(Order::Show(number, notice)).await.unwrap();
            let shown = timeout(LONG, seen.recv()).await.unwrap().unwrap();
            assert_eq!(shown, ("Alice <3".into(), "a &lt;b&gt; &amp; c".into()));
        }

        let context = SignalContext::new(&desktop, PLACE).unwrap();
        // Another program has notices as well.
        Desktop::notification_closed(&context, 1, 1).await.unwrap();
        Desktop::action_invoked(&context, 7, CLICK.to_owned())
            .await
            .unwrap();
        assert_eq!(
            timeout(LONG, heard.recv()).await.unwrap(),
            Some((1, Fate::Clicked))
        );
        Desktop::notification_closed(&context, 7, 2).await.unwrap();
        Desktop::notification_closed(&context, 8, 2).await.unwrap();
        assert_eq!(
            timeout(LONG, heard.recv()).await.unwrap(),
            Some((2, Fate::Gone))
        );
    }
}
