//! What the system does for the app besides showing its window: the icon beside the clock,
//! notifications, keys in other windows, links, and the start with the computer.
//!
//! There is nothing of it until [`System::begin`], and never where a script plays the app.
//! Then [`Host`](veyvox_ui::Host) says that the computer cannot do it.

mod autostart;
mod keys;
mod menus;
mod outlet;
mod parts;

use std::{cell::OnceCell, mem::replace, time::Duration};

use tokio::sync::watch;
use veyvox_locale::Catalog;
use veyvox_native::inbox::Calls;
use veyvox_platform::{instance::Instance, notices::Permission};
use veyvox_ui::{Autostart, Call, Notice, Notices, WindowShape, WindowState};

#[cfg(target_os = "linux")]
pub(crate) use self::keys::desktop::NAME as DESKTOP_KEYS;
use self::parts::Parts;
pub(crate) use self::{autostart::adopted as adopted_autostart, keys::GlobalKeyboard};
use crate::{
    computer::Computer,
    recovery::Pulse,
    shell::{Order, Orders},
};

/// What happens outside of the window, and what shows there.
pub(crate) struct System {
    pub(crate) calls: Calls,
    pub(crate) keys: GlobalKeyboard,
    /// Whether somebody sees the window, and uses it.
    view: watch::Sender<WindowState>,
    /// Tells from outside whether the window works.
    pub(crate) pulse: Pulse,
    parts: OnceCell<Parts>,
}

/// How this start came about.
pub(crate) struct Start {
    /// Hears about the next ones. `None` if the system lets nobody be the only one.
    pub(crate) instance: Option<Instance>,
    pub(crate) arguments: Vec<String>,
}

impl System {
    pub(crate) fn new() -> Self {
        Self {
            calls: Calls::default(),
            keys: GlobalKeyboard::new(),
            view: watch::Sender::new(WindowState {
                is_visible: true,
                is_in_front: false,
                shape: WindowShape::Free,
            }),
            pulse: Pulse::default(),
            parts: OnceCell::new(),
        }
    }

    /// Everything of it is there from now on. Only on the thread of the window, once the
    /// loop of the window was made and before it runs. Needs a tokio runtime.
    pub(crate) fn begin(computer: &Computer, orders: Orders, start: Start) {
        let system = &computer.system;
        system.keys.begin(&computer.identity, &computer.files);
        let parts = Parts::begin(computer, orders, start);
        if system.parts.set(parts).is_err() {
            tracing::error!("the system was asked for everything twice");
        }
    }

    /// Whether somebody uses the window.
    pub(crate) fn has_attention(&self) -> bool {
        self.view.borrow().is_in_front
    }

    pub(crate) fn view(&self) -> watch::Receiver<WindowState> {
        self.view.subscribe()
    }

    /// Whether anything of the window can be seen.
    pub(crate) fn set_visible(&self, is_visible: bool) {
        self.view
            .send_if_modified(|view| replace(&mut view.is_visible, is_visible) != is_visible);
    }

    pub(crate) fn is_visible(&self) -> bool {
        self.view.borrow().is_visible
    }

    /// How much of the screen the window takes.
    pub(crate) fn shape(&self) -> WindowShape {
        self.view.borrow().shape
    }

    pub(crate) fn set_shape(&self, shape: WindowShape) {
        self.view
            .send_if_modified(|view| replace(&mut view.shape, shape) != shape);
    }

    pub(crate) fn set_attention(&self, has_attention: bool) {
        let is_new = self.view.send_if_modified(|view| {
            replace(&mut view.is_in_front, has_attention) != has_attention
        });
        if is_new && has_attention {
            self.keys.look_again();
            self.calls.tell(Call::Check {
                network_changed: false,
            });
        }
    }

    /// Everything that the app shows outside of its window is in this language.
    pub(crate) fn speak(&self, computer: &Computer, catalog: Catalog) {
        #[cfg(target_os = "linux")]
        self.keys.speak(&catalog);
        if let Some(parts) = self.parts.get() {
            parts.speak(computer, catalog);
        }
    }

    pub(crate) fn update_menus(&self, computer: &Computer) {
        if let Some(parts) = self.parts.get() {
            parts.update_menus(computer);
        }
    }

    pub(crate) fn show_waiting(&self, computer: &Computer, count: u32) {
        if let Some(parts) = self.parts.get() {
            parts.show_waiting(computer, count);
        }
    }

    pub(crate) fn notices(&self) -> Notices {
        match self.parts.get().map(|parts| parts.notices.permission()) {
            None | Some(Permission::Missing) => Notices::Missing,
            Some(Permission::Blocked) => Notices::Blocked,
            Some(Permission::Ready) => Notices::Ready,
        }
    }

    pub(crate) fn notify(&self, notice: Notice) {
        if let Some(parts) = self.parts.get() {
            let Notice { title, text, about } = notice;
            let notice = veyvox_platform::notices::Notice { title, text };
            parts.notices.show(&notice, about.goal());
        }
    }

    pub(crate) fn autostart(&self) -> impl Future<Output = Option<Autostart>> + use<> {
        let switch = self.parts.get().and_then(|parts| parts.autostart.clone());
        async move { switch?.read().await }
    }

    pub(crate) fn set_autostart(
        &self,
        wanted: Autostart,
    ) -> impl Future<Output = Option<Autostart>> + use<> {
        let switch = self.parts.get().and_then(|parts| parts.autostart.clone());
        async move { switch?.write(wanted).await }
    }

    /// Whether macOS starts the app because somebody logged in, who wants no window then.
    #[cfg(target_os = "macos")]
    pub(crate) fn is_hidden_login(&self) -> bool {
        let switch = self.parts.get().and_then(|parts| parts.autostart.as_ref());
        veyvox_platform::mac::was_started_by_login()
            && switch.is_some_and(autostart::Switch::is_hidden)
    }

    /// Asks the thread of the window for something.
    pub(crate) fn order(&self, order: Order) {
        if let Some(parts) = self.parts.get() {
            parts.orders.give(order);
        }
    }

    /// Asks the thread of the window for something, later.
    pub(crate) fn order_after(&self, wait: Duration, order: Order) {
        if let Some(parts) = self.parts.get() {
            let orders = parts.orders.clone();
            tokio::spawn(async move {
                tokio::time::sleep(wait).await;
                orders.give(order);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn without_a_system_nothing_is_offered() {
        let system = System::new();

        assert_eq!(system.notices(), Notices::Missing);
        assert_eq!(system.autostart().await, None);
        assert!(!system.has_attention());
    }

    #[tokio::test]
    async fn whoever_comes_back_to_the_window_wants_a_connection_that_works() {
        let system = System::new();
        system.set_attention(true);
        // They did not go away meanwhile.
        system.set_attention(true);
        system.calls.tell(Call::Looks);

        let check = Call::Check {
            network_changed: false,
        };
        assert_eq!(system.calls.next().await, check);
        assert_eq!(system.calls.next().await, Call::Looks);
    }
}
