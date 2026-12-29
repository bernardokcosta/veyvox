//! The icon as a `StatusNotifierItem`, and its menu as a `dbusmenu`: two things that the
//! desktop asks for through D-Bus, and draws itself.

mod item;
mod menu;

use tokio::{sync::mpsc, task::JoinHandle};
use zbus::{
    Connection, connection::Builder, export::futures_util::StreamExt as _, fdo::DBusProxy, proxy,
};

use self::{item::Item, menu::Menu};
use crate::{
    identity::Identity,
    tray::{Hear, Line},
};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const ITEM: &str = "/StatusNotifierItem";
const MENU: &str = "/MenuBar";

pub(crate) struct Shown {
    menus: mpsc::UnboundedSender<Vec<Line>>,
    task: JoinHandle<()>,
}

impl Shown {
    #[expect(clippy::unnecessary_wraps, reason = "other systems can refuse at once")]
    pub(crate) fn new(
        identity: &Identity,
        lines: Vec<Line>,
        hear: Hear,
    ) -> Result<Self, zbus::Error> {
        let (menus, changes) = mpsc::unbounded_channel();
        let item = Item::new(identity, Hear::clone(&hear));
        let menu = Menu::new(lines, hear);
        let task = tokio::spawn(async move {
            let result = async {
                let connection = Builder::session()?.serve_at(ITEM, item)?;
                let connection = connection.serve_at(MENU, menu)?.build().await?;
                tokio::try_join!(stay(&connection), change(&connection, changes))
            };
            if let Err(error) = result.await {
                tracing::info!(%error, "the desktop shows no icon");
            }
        });
        Ok(Self { menus, task })
    }

    pub(crate) fn set(&self, lines: Vec<Line>) {
        // Without a desktop nobody sees the menu.
        let _ = self.menus.send(lines);
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        // The connection ends with it, and the desktop takes the icon away.
        self.task.abort();
    }
}

#[proxy(
    interface = "org.kde.StatusNotifierWatcher",
    default_service = "org.kde.StatusNotifierWatcher",
    default_path = "/StatusNotifierWatcher",
    gen_blocking = false
)]
trait Watcher {
    fn register_status_notifier_item(&self, service: &str) -> zbus::Result<()>;
}

/// Says that there is an icon, and says it again whenever the panel is a new one.
async fn stay(connection: &Connection) -> zbus::Result<()> {
    let bus = DBusProxy::new(connection).await?;
    let changes = bus.receive_name_owner_changed_with_args(&[(0, WATCHER)]);
    let mut changes = changes.await?;
    register(connection).await;
    while let Some(change) = changes.next().await {
        if change.args()?.new_owner().is_some() {
            register(connection).await;
        }
    }
    Ok(())
}

async fn register(connection: &Connection) {
    let result = async {
        let name = connection.unique_name().map(ToString::to_string);
        let watcher = WatcherProxy::new(connection).await?;
        // The name of this program on the bus. It has only one icon.
        watcher
            .register_status_notifier_item(&name.unwrap_or_default())
            .await
    };
    if let Err(error) = result.await {
        tracing::info!(%error, "no panel shows the icon now");
    }
}

async fn change(
    connection: &Connection,
    mut changes: mpsc::UnboundedReceiver<Vec<Line>>,
) -> zbus::Result<()> {
    let menu = connection
        .object_server()
        .interface::<_, Menu>(MENU)
        .await?;
    while let Some(lines) = changes.recv().await {
        let revision = menu.get_mut().await.set(lines);
        Menu::layout_updated(menu.signal_context(), revision, 0).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
