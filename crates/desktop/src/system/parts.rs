//! Everything that the app has outside of its window.

use std::{cell::RefCell, fs, io, mem::discriminant, path::Path};

use tokio::{
    runtime::Handle,
    task::{JoinSet, spawn_blocking},
};
use veyvox_locale::{Catalog, Language};
use veyvox_platform::{
    badge::Badge,
    notices::Notices,
    pictures,
    power::{self, Power, PowerWatch},
    registration,
    tray::Tray,
};
use veyvox_ui::{Call, Goal, Host as _};

use super::{
    Start,
    autostart::Switch,
    menus::{self, Chosen, Updates},
    outlet::Outlet,
};
use crate::{
    computer::Computer,
    shell::{Order, Orders},
};

/// The picture of the app as a file, for systems that want one.
const ICON: &str = "icon.png";

pub(super) struct Parts {
    pub(super) autostart: Option<Switch>,
    pub(super) notices: Notices<Option<Goal>>,
    pub(super) orders: Orders,
    shown: RefCell<Shown>,
    outlet: Outlet,
    /// They end with this.
    _tasks: JoinSet<()>,
    _power: Option<PowerWatch>,
    #[cfg(target_os = "macos")]
    _delegate: Option<veyvox_platform::mac::Delegate>,
}

/// What somebody sees of the app outside of its window.
struct Shown {
    catalog: Catalog,
    badge: Badge,
    waiting: u32,
    tray: Option<Tray<Chosen>>,
    #[cfg(target_os = "macos")]
    menu: veyvox_platform::mac::AppMenu<Chosen>,
}

impl Parts {
    pub(super) fn begin(computer: &Computer, orders: Orders, start: Start) -> Self {
        let identity = &computer.identity;
        let outlet = Outlet {
            calls: computer.system.calls.clone(),
            orders: orders.clone(),
            http: computer.http.clone(),
            resources: computer.resources.clone(),
            runtime: Handle::current(),
        };

        let icon = computer.files.folder().join(ICON);
        if let Err(error) = write_icon(&icon) {
            tracing::warn!(%error, "there is no file with the icon");
        }
        spawn_blocking({
            let (identity, icon) = (identity.clone(), icon.clone());
            move || registration::register(&identity, &icon)
        });
        let autostart = Switch::new(identity, computer.files.clone());
        if let Some(autostart) = &autostart {
            autostart.renew();
        }
        spawn_blocking(power::raise_priority);

        Self {
            autostart,
            notices: Notices::new(identity, &icon, {
                let outlet = outlet.clone();
                move |goal| outlet.open(goal)
            }),
            orders,
            shown: RefCell::new(Shown {
                catalog: Catalog::load(Language::En),
                badge: Badge::new(identity),
                waiting: 0,
                tray: None,
                #[cfg(target_os = "macos")]
                menu: veyvox_platform::mac::AppMenu::new({
                    let outlet = outlet.clone();
                    move |chosen| outlet.chosen(chosen)
                }),
            }),
            _tasks: tasks(computer, &outlet, start),
            _power: PowerWatch::new({
                let calls = outlet.calls.clone();
                let (orders, pulse) = (outlet.orders.clone(), computer.system.pulse.clone());
                let see = move |are_dark| {
                    pulse.set_dark(are_dark);
                    orders.give(Order::Screens { are_dark });
                };
                move |power| match power {
                    Power::Sleeps => {}
                    Power::Woke => {
                        let network_changed = true;
                        calls.tell(Call::Check { network_changed });
                    }
                    Power::Dark => see(true),
                    Power::Lit => see(false),
                }
            }),
            #[cfg(target_os = "macos")]
            _delegate: veyvox_platform::mac::Delegate::new({
                use veyvox_platform::mac::News;
                let outlet = outlet.clone();
                move |news| match news {
                    News::Show => outlet.open(None),
                    News::Open(links) => outlet.started(links.iter().map(String::as_str)),
                }
            }),
            outlet,
        }
    }

    pub(super) fn speak(&self, computer: &Computer, catalog: Catalog) {
        self.shown.borrow_mut().catalog = catalog;
        self.update_menus(computer);
        let waiting = self.shown.borrow().waiting;
        if waiting > 0 {
            self.show_waiting(computer, waiting);
        }
    }

    /// The icon beside the clock comes with its first menu.
    pub(super) fn update_menus(&self, computer: &Computer) {
        let shown = &mut *self.shown.borrow_mut();
        let state = computer.updates().borrow().clone();
        let updates = Updates {
            way: computer.update_way(),
            state: &state,
        };
        let items = menus::tray(&shown.catalog, &updates);
        if let Some(tray) = &mut shown.tray {
            tray.set(items);
        } else {
            let outlet = self.outlet.clone();
            let used = move |used| outlet.used(used);
            shown.tray = Tray::new(&computer.identity, items, used);
        }
        #[cfg(target_os = "macos")]
        shown.menu.set(menus::mac::app(&shown.catalog, &updates));
    }

    pub(super) fn show_waiting(&self, computer: &Computer, count: u32) {
        let shown = &mut *self.shown.borrow_mut();
        shown.waiting = count;
        if let Some(window) = computer.window() {
            let description =
                shown
                    .catalog
                    .count("native:badge.description", u64::from(count), &[]);
            shown.badge.show(&window, count, &description);
        }
    }
}

/// What goes on for as long as the app runs.
fn tasks(computer: &Computer, outlet: &Outlet, start: Start) -> JoinSet<()> {
    let mut tasks = JoinSet::new();
    let Start {
        instance,
        arguments,
    } = start;
    // Without a link this start is like any other, and may stay hidden.
    let link = veyvox_platform::links::Link::among(arguments.iter().map(String::as_str))
        .or_else(|| computer.updater.take_link());
    if let Some(goal) = link.and_then(super::outlet::goal) {
        outlet.open(Some(goal));
    }
    if let Some(mut instance) = instance {
        let outlet = outlet.clone();
        tasks.spawn(async move {
            loop {
                let arguments = instance.next().await;
                outlet.started(arguments.iter().map(String::as_str));
            }
        });
    }

    let mut updates = computer.updates();
    let orders = outlet.orders.clone();
    tasks.spawn(async move {
        let mut before = discriminant(&*updates.borrow_and_update());
        while updates.changed().await.is_ok() {
            let now = discriminant(&*updates.borrow_and_update());
            // The menus say nothing of every percent.
            if now != before {
                before = now;
                orders.give(Order::UpdateMenus);
            }
        }
    });
    tasks
}

/// Writes it once, and again when it is another one.
fn write_icon(path: &Path) -> io::Result<()> {
    if fs::read(path).is_ok_and(|kept| kept == pictures::APP) {
        return Ok(());
    }
    fs::write(path, pictures::APP)
}
