use std::{collections::HashMap, time::Duration};

use tokio::time::timeout;
use zbus::{
    interface,
    zvariant::{OwnedValue, Structure},
};

use super::*;
use crate::tray::{Tray, Used};

const LONG: Duration = Duration::from_secs(5);

/// A panel that shows icons.
struct Panel(mpsc::UnboundedSender<String>);

#[interface(name = "org.kde.StatusNotifierWatcher")]
impl Panel {
    fn register_status_notifier_item(&self, service: String) {
        self.0.send(service).unwrap();
    }
}

fn items(last: &str) -> Vec<crate::tray::Item<char>> {
    use crate::tray::Item as Line;
    let action = |action, label: &str, is_enabled| Line::Action {
        action,
        label: label.to_owned(),
        is_enabled,
    };
    vec![
        action('s', "Show_it", true),
        Line::Separator,
        action('q', last, false),
    ]
}

type Layout = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);

/// What a panel reads of each line: its number, and its label or kind.
async fn lines(panel: &Connection, icon: &str) -> Vec<(i32, String, bool)> {
    let what = (0, -1, Vec::<String>::new());
    let call = panel.call_method(
        Some(icon),
        MENU,
        Some("com.canonical.dbusmenu"),
        "GetLayout",
        &what,
    );
    let answer = call.await.unwrap();
    let (_, (_, _, children)): (u32, Layout) = answer.body().deserialize().unwrap();
    children
        .into_iter()
        .map(|line| {
            let line: Structure<'_> = line.try_into().unwrap();
            let (number, about, _): (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>) =
                line.try_into().unwrap();
            let label = about.get("label").or(about.get("type")).unwrap();
            let is_enabled = about.get("enabled");
            (
                number,
                String::try_from(label.try_clone().unwrap()).unwrap(),
                is_enabled.is_some_and(|it| bool::try_from(it).unwrap()),
            )
        })
        .collect()
}

/// Needs a bus of its own: `dbus-run-session cargo test -- --ignored`.
#[tokio::test]
#[ignore = "shows an icon"]
async fn a_panel_shows_the_icon_and_its_menu() {
    let (tell, mut icons) = mpsc::unbounded_channel();
    let (tell_use, mut uses) = mpsc::unbounded_channel();
    let on_use = move |what| tell_use.send(what).unwrap();
    let mut tray = Tray::new(&Identity::real(), items("Quit"), on_use).unwrap();
    // The panel starts after the app.
    let panel = Builder::session().unwrap().name(WATCHER).unwrap();
    let panel = panel
        .serve_at("/StatusNotifierWatcher", Panel(tell))
        .unwrap();
    let panel = panel.build().await.unwrap();
    let icon = timeout(LONG, icons.recv()).await.unwrap().unwrap();

    let first = lines(&panel, &icon).await;
    let labels: Vec<_> = first.iter().map(|it| (it.1.as_str(), it.2)).collect();
    assert_eq!(
        labels,
        [("Show__it", true), ("separator", false), ("Quit", false)]
    );
    let item = Some("org.kde.StatusNotifierItem");
    panel
        .call_method(Some(icon.as_str()), ITEM, item, "Activate", &(1, 1))
        .await
        .unwrap();
    assert_eq!(timeout(LONG, uses.recv()).await.unwrap(), Some(Used::Icon));

    let click = |number: i32| {
        let body = (number, "clicked", zbus::zvariant::Value::from(0), 0_u32);
        let (panel, icon) = (panel.clone(), icon.clone());
        async move {
            let menu = Some("com.canonical.dbusmenu");
            panel
                .call_method(Some(icon), MENU, menu, "Event", &body)
                .await
                .unwrap();
        }
    };
    click(first[0].0).await;
    assert_eq!(
        timeout(LONG, uses.recv()).await.unwrap(),
        Some(Used::Item('s'))
    );

    tray.set(items("End"));
    let changed = async {
        loop {
            let lines = lines(&panel, &icon).await;
            if lines[2].1 == "End" {
                return lines;
            }
        }
    };
    let next = timeout(LONG, changed).await.unwrap();
    // What was open before leads nowhere.
    click(first[0].0).await;
    click(next[2].0).await;
    assert_eq!(
        timeout(LONG, uses.recv()).await.unwrap(),
        Some(Used::Item('q'))
    );
    drop(tray);
}
