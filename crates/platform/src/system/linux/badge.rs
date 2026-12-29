//! A number on the icon of the app in a dock, as Unity began it and KDE and others know it.

use std::collections::HashMap;

use raw_window_handle::HasWindowHandle;
use tokio::{sync::watch, task::JoinHandle};
use zbus::{Connection, zvariant::Value};

use crate::identity::Identity;

pub(crate) struct Shown {
    count: watch::Sender<u32>,
    task: JoinHandle<()>,
}

impl Shown {
    pub(crate) fn new(identity: &Identity) -> Self {
        let app = format!("application://{}.desktop", identity.id);
        let (count, counts) = watch::channel(0);
        let task = tokio::spawn(async move {
            let result = async { tell(&Connection::session().await?, &app, counts).await };
            if let Err(error) = result.await {
                tracing::info!(%error, "no dock shows how many messages wait");
            }
        });
        Self { count, task }
    }

    pub(crate) fn show(&self, _window: &impl HasWindowHandle, count: u32, _description: &str) {
        self.count.send_replace(count);
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn tell(
    connection: &Connection,
    app: &str,
    mut counts: watch::Receiver<u32>,
) -> zbus::Result<()> {
    while counts.changed().await.is_ok() {
        let count = *counts.borrow_and_update();
        let about = HashMap::from([
            ("count", Value::from(i64::from(count))),
            ("count-visible", Value::from(count > 0)),
        ]);
        let place = "/com/canonical/Unity/LauncherEntry";
        let interface = "com.canonical.Unity.LauncherEntry";
        connection
            .emit_signal(None::<&str>, place, interface, "Update", &(app, about))
            .await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use tokio::net::UnixStream;
    use zbus::{
        MessageStream, connection::Builder, export::futures_util::StreamExt as _,
        zvariant::OwnedValue,
    };

    use super::*;

    #[tokio::test]
    async fn the_dock_is_told_the_number() {
        let (own, other) = UnixStream::pair().unwrap();
        let guid = zbus::Guid::generate();
        let (own, other) = tokio::join!(
            Builder::unix_stream(own).p2p().build(),
            Builder::unix_stream(other)
                .server(guid)
                .unwrap()
                .p2p()
                .build(),
        );
        let (own, mut signals) = (own.unwrap(), MessageStream::from(other.unwrap()));
        let (count, counts) = watch::channel(0);
        tokio::spawn(async move { tell(&own, "application://x.desktop", counts).await });

        for (number, is_visible) in [(3, true), (0, false)] {
            count.send_replace(number);
            let signal = signals.next().await.unwrap().unwrap();
            let (app, about): (String, HashMap<String, OwnedValue>) =
                signal.body().deserialize().unwrap();
            assert_eq!(app, "application://x.desktop");
            assert_eq!(i64::try_from(&about["count"]), Ok(i64::from(number)));
            assert_eq!(bool::try_from(&about["count-visible"]), Ok(is_visible));
        }
    }
}
