//! The life of the window: it hides instead of closing, comes back where it was, and does
//! what is asked of it from outside.

#[cfg(any(target_os = "macos", test))]
mod edit;
mod grip;
mod orders;
mod place;

use std::{cell::Cell, rc::Rc, sync::mpsc, time::Duration};

use dioxus_native::{
    DioxusNativeApplication,
    winit::{
        application::ApplicationHandler,
        event::{DeviceEvent, DeviceId, StartCause, WindowEvent},
        event_loop::ActiveEventLoop,
        window::{Window, WindowId},
    },
};

#[cfg(target_os = "macos")]
pub(crate) use self::edit::Edit;
#[cfg(feature = "stage")]
pub(crate) use self::place::SIZE;
pub(crate) use self::{
    grip::Grip,
    orders::{Order, Orders},
    place::{LEAST_SIZE, Place},
};
use veyvox_ui::{Host as _, TitleBar, WindowShape};

use self::grip::Heard;
use crate::{computer::Computer, pages::Hands};

/// Somebody who moves the window is not written down with every step.
const KEEP_AFTER: Duration = Duration::from_millis(300);

/// Between the system and the user interface.
pub(crate) struct Shell {
    /// Draws, and hears the mouse and the keys.
    page: DioxusNativeApplication,
    computer: Rc<Computer>,
    /// Hears the mouse and the keyboard first.
    hands: Rc<Hands>,
    orders: mpsc::Receiver<Order>,
    place: Place,
    /// Whether [`Order::KeepPlace`] is on its way.
    is_place_moving: bool,
    presence: Presence,
    /// Whether every screen is off.
    is_dark: bool,
    /// Set after the first picture, and the app ends then.
    trial: Option<Rc<Cell<bool>>>,
}

/// Whether there is something to see of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Presence {
    /// The app starts, and shows it once it is there.
    Coming,
    /// Only the icon beside the clock is there.
    Hidden,
    Shown,
    /// It goes away once it does not fill the screen any more: macOS would leave that empty.
    Leaving,
}

impl Shell {
    pub(crate) fn new(
        page: DioxusNativeApplication,
        computer: Rc<Computer>,
        hands: Rc<Hands>,
        orders: mpsc::Receiver<Order>,
        place: Place,
        starts_hidden: bool,
    ) -> Self {
        Self {
            page,
            computer,
            hands,
            orders,
            place,
            is_place_moving: false,
            presence: if starts_hidden {
                Presence::Hidden
            } else {
                Presence::Coming
            },
            is_dark: false,
            trial: None,
        }
    }

    /// The same, but it only shows that the app can draw: it says so and quits.
    pub(crate) fn ending_once_drawn(mut self, is_drawn: Rc<Cell<bool>>) -> Self {
        self.trial = Some(is_drawn);
        self
    }

    /// Where the window was the last time.
    pub(crate) fn last_place(computer: &Computer) -> Place {
        Place::read(computer.files.read(place::NAME).as_deref())
    }

    fn is_shown(&self) -> bool {
        matches!(self.presence, Presence::Shown | Presence::Leaving)
    }

    fn obey(&mut self, event_loop: &dyn ActiveEventLoop, order: Order) {
        match order {
            Order::Show => self.show(event_loop),
            Order::Hide => self.hide(event_loop),
            Order::ShowOrHide if self.is_shown() => self.hide(event_loop),
            Order::ShowOrHide => self.show(event_loop),
            Order::Quit => self.quit(event_loop),
            Order::Screens { are_dark } => self.set_dark(event_loop, are_dark),
            Order::KeepPlace => {
                self.is_place_moving = false;
                self.keep_place();
            }
            Order::CheckForUpdate => self.computer.check_for_update(),
            Order::InstallUpdate => self.computer.install_update(),
            Order::UpdateMenus => self.computer.system.update_menus(&self.computer),
            #[cfg(target_os = "macos")]
            Order::Edit(edit) => {
                if let Some(window) = self.computer.window() {
                    for event in edit.events() {
                        self.page.window_event(event_loop, window.id(), event);
                    }
                }
            }
        }
    }

    fn show(&mut self, event_loop: &dyn ActiveEventLoop) {
        let Some(window) = self.computer.window() else {
            return;
        };
        let was_shown = self.is_shown();
        self.presence = Presence::Shown;
        if !was_shown {
            window.set_visible(true);
            // Only now: Windows shows a window that it makes larger.
            if self.place.is_maximized() && !window.is_maximized() {
                window.set_maximized(true);
            }
            self.set_drawn(event_loop, &*window, true);
        }
        if window.is_minimized() == Some(true) {
            window.set_minimized(false);
        }
        window.focus_window();
        self.computer.system.set_visible(!self.is_dark);
    }

    /// A driver can keep whoever draws waiting until a screen is on again.
    fn set_dark(&mut self, event_loop: &dyn ActiveEventLoop, is_dark: bool) {
        // Whoever only tries whether it can draw has nobody to draw for anyway.
        if self.is_dark == is_dark || self.trial.is_some() {
            return;
        }
        self.is_dark = is_dark;
        let Some(window) = self.computer.window().filter(|_| self.is_shown()) else {
            return;
        };
        self.set_drawn(event_loop, &*window, true);
        let size = window.surface_size();
        self.computer
            .system
            .set_visible(!is_dark && size.width > 0 && size.height > 0);
    }

    fn hide(&mut self, event_loop: &dyn ActiveEventLoop) {
        let Some(window) = self.computer.window() else {
            return;
        };
        self.keep_place();
        if cfg!(target_os = "macos") && window.fullscreen().is_some() {
            self.presence = Presence::Leaving;
            window.set_fullscreen(None);
            return;
        }
        self.presence = Presence::Hidden;
        self.set_drawn(event_loop, &*window, false);
        window.set_visible(false);
        #[cfg(target_os = "linux")]
        self.take_away(&*window);
        self.computer.set_attention(false);
        self.computer.system.set_visible(false);
    }

    /// Wayland knows no hidden windows, only some without a picture.
    #[cfg(target_os = "linux")]
    fn take_away(&self, window: &dyn Window) {
        use dioxus_native::winit::platform::wayland::WindowExtWayland as _;
        use veyvox_platform::wayland;

        #[expect(clippy::cast_possible_truncation, reason = "both are small")]
        let least = (LEAST_SIZE.width as i32, LEAST_SIZE.height as i32);
        let known = wayland::Known {
            title: &window.title(),
            app_id: &self.computer.identity.id,
            least,
        };
        wayland::hide(window, window.xdg_toplevel(), known);
    }

    /// Says whether there is anybody to draw for.
    fn set_drawn(&mut self, event_loop: &dyn ActiveEventLoop, window: &dyn Window, is_drawn: bool) {
        let event = WindowEvent::Occluded(!is_drawn || self.is_dark);
        self.page.window_event(event_loop, window.id(), event);
    }

    fn quit(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.keep_place();
        let Some(window) = self.computer.window() else {
            event_loop.exit();
            return;
        };
        // For the page this is the end: it lets go of the window and leaves.
        self.page
            .window_event(event_loop, window.id(), WindowEvent::CloseRequested);
        // Nothing may hold a window after the loop: some systems do not survive it.
        self.computer.forget_window();
    }

    fn keep_place(&mut self) {
        let Some(window) = self.computer.window().filter(|_| self.is_shown()) else {
            return;
        };
        let place = Place::of(&*window, self.place);
        if place == self.place {
            return;
        }
        self.place = place;
        if let Some(written) = place.written() {
            self.computer.files.write(place::NAME, written);
        }
    }

    /// Tells the page how much of the screen the window takes.
    fn look_at_shape(&self) {
        if let Some(window) = self.computer.window() {
            self.computer.system.set_shape(shape(&*window));
        }
    }

    /// What is left of an event for the page, after the edges of the window.
    fn hear_at_window(&self, event: WindowEvent) -> Option<WindowEvent> {
        let Some(window) = self.computer.window() else {
            return Some(event);
        };
        let has_edges = self.computer.title_bar() == Some(TitleBar::Whole);
        let grip = &self.computer.grip;
        let shape = self.computer.system.shape();
        match grip.hear(event, &*window, shape, has_edges) {
            Heard::Event(event) | Heard::Instead(event) => Some(event),
            Heard::Nothing => None,
        }
    }

    fn moved(&mut self) {
        if !self.is_place_moving && self.is_shown() {
            self.is_place_moving = true;
            self.computer
                .system
                .order_after(KEEP_AFTER, Order::KeepPlace);
        }
    }
}

fn shape(window: &dyn Window) -> WindowShape {
    if window.fullscreen().is_some() {
        WindowShape::Full
    } else if window.is_maximized() {
        WindowShape::Maximized
    } else {
        WindowShape::Free
    }
}

impl ApplicationHandler for Shell {
    fn new_events(&mut self, event_loop: &dyn ActiveEventLoop, cause: StartCause) {
        #[cfg(target_os = "macos")]
        if cause == StartCause::Init && self.computer.system.is_hidden_login() {
            self.presence = Presence::Hidden;
        }
        self.page.new_events(event_loop, cause);
    }

    fn resumed(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.page.resumed(event_loop);
    }

    fn suspended(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.page.suspended(event_loop);
    }

    fn destroy_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.page.destroy_surfaces(event_loop);
    }

    fn about_to_wait(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.page.about_to_wait(event_loop);
    }

    fn can_create_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        let is_first = self.computer.window().is_none();
        self.page.can_create_surfaces(event_loop);
        let Some(window) = self.computer.window().filter(|_| is_first) else {
            return;
        };
        self.place.restore(&*window);
        self.look_at_shape();
        if self.presence == Presence::Coming {
            self.show(event_loop);
        } else {
            // Without this Wayland would show it with the first picture.
            self.set_drawn(event_loop, &*window, false);
        }
    }

    fn window_event(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        let Some(event) = self.hands.hear(event) else {
            return;
        };
        let Some(event) = self.hear_at_window(event) else {
            return;
        };
        match event {
            WindowEvent::CloseRequested => return self.hide(event_loop),
            // A window that is hidden stays it, whatever the system thinks.
            WindowEvent::Occluded(false) if !self.is_shown() || self.is_dark => return,
            WindowEvent::Focused(has_focus) => self.computer.set_attention(has_focus),
            WindowEvent::Occluded(is_covered) => self.computer.system.set_visible(!is_covered),
            WindowEvent::SurfaceResized(size) => {
                // Windows says so when it is minimized.
                let is_there = size.width > 0 && size.height > 0;
                self.computer
                    .system
                    .set_visible(is_there && self.is_shown() && !self.is_dark);
                self.look_at_shape();
                self.moved();
            }
            WindowEvent::Moved(_) => self.moved(),
            _ => {}
        }
        let is_picture = matches!(event, WindowEvent::RedrawRequested);
        let press = matches!(event, WindowEvent::PointerButton { .. }).then(|| event.clone());
        let pulse = &self.computer.system.pulse;
        pulse.set_drawing(is_picture);
        self.page.window_event(event_loop, window_id, event);
        pulse.set_drawing(false);
        if let Some(release) = self.computer.grip.release(press) {
            self.page.window_event(event_loop, window_id, release);
        }
        if is_picture && let Some(is_drawn) = self.trial.take() {
            is_drawn.set(true);
            return self.quit(event_loop);
        }
        if self.presence == Presence::Leaving
            && let Some(window) = self.computer.window()
            && window.fullscreen().is_none()
        {
            self.hide(event_loop);
        }
    }

    fn device_event(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        device_id: Option<DeviceId>,
        event: DeviceEvent,
    ) {
        self.hands.hear_device(&event);
        self.page.device_event(event_loop, device_id, event);
    }

    fn proxy_wake_up(&mut self, event_loop: &dyn ActiveEventLoop) {
        while let Ok(order) = self.orders.try_recv() {
            self.obey(event_loop, order);
        }
        self.page.proxy_wake_up(event_loop);
    }

    #[cfg(target_os = "macos")]
    fn macos_handler(
        &mut self,
    ) -> Option<&mut dyn dioxus_native::winit::platform::macos::ApplicationHandlerExtMacOS> {
        self.page.macos_handler()
    }
}
