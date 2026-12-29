//! What `winit` has for other systems, for a window that an activity of our own has.
//!
//! What `winit` brings for Android takes an activity of its own kind and knows neither what a
//! keyboard on the screen writes nor what the system covers. Here Java says all of it, see
//! `Page.java`, and the thread that draws outlives the activity: a call goes on when Android
//! takes the window away and makes another one later.

mod clipboard;
mod keys;
mod queue;
mod view;

use std::{cell::Cell, sync::Arc, time::Instant};

use dpi::{PhysicalPosition, PhysicalSize};
use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle};
use winit_core::{
    application::ApplicationHandler,
    cursor::{CustomCursor, CustomCursorSource},
    data_transfer::{DataTransferId, DataTransferSend, TransferType},
    error::{CreateWindowError, CustomCursorError, TransferError},
    event::{
        ButtonSource, ElementState, FingerId, Force, MouseButton, MouseScrollDelta, PointerKind,
        PointerSource, ScrollSource, StartCause, SurfaceSizeWriter, TouchPhase, WindowEvent,
    },
    event_loop::{
        ActiveEventLoop, AsyncRequestSerial, ControlFlow, DeviceEvents, EventLoopProxy,
        EventLoopProxyProvider, OwnedDisplayHandle,
    },
    monitor::MonitorHandle,
    window::{Theme, Window, WindowAttributes},
};

use crate::spoken::Wish;

use self::view::View;
pub(crate) use self::{
    queue::{Edit, Event, Finger, Gesture, Key},
    view::{Shared, WINDOW},
};

/// The loop of the thread that draws.
#[derive(Debug)]
pub(crate) struct Loop {
    shared: Arc<Shared>,
    control_flow: Cell<ControlFlow>,
    is_ending: Cell<bool>,
    /// How many times a first finger went down.
    gestures: Cell<u32>,
    /// Whether the fingers that are down are for a page of others.
    is_given: Cell<bool>,
    clipboard: clipboard::Clipboard,
}

/// Wakes it from any thread.
#[derive(Debug)]
struct Waker(Arc<Shared>);

impl EventLoopProxyProvider for Waker {
    fn wake_up(&self) {
        self.0.queue.wake();
    }
}

#[derive(Debug)]
struct Display;

impl HasDisplayHandle for Display {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::android())
    }
}

/// What only this window has, beside everything that `winit` knows.
pub(crate) trait Extras {
    /// The keyboard of the screen changed the text of the field that somebody writes in.
    fn edit(&mut self, event_loop: &dyn ActiveEventLoop, edit: Edit);
    /// Whoever reads the page aloud wants something of it.
    fn spoken(&mut self, event_loop: &dyn ActiveEventLoop, wish: Wish);
    /// The keyboard leaves another part of the page, see [`Shared::room`].
    fn covered(&mut self, room: Option<f64>);
    /// A first finger went down there. Whether it is for a page of others, which hears of it
    /// and of all that follow in another way.
    fn give(&mut self, gesture: u32, x: f32, y: f32) -> bool;
}

impl Loop {
    /// The loop, and what gives things to it.
    pub(crate) fn new() -> (Self, Arc<Shared>) {
        let shared = Arc::new(Shared::new());
        let this = Self {
            shared: Arc::clone(&shared),
            control_flow: Cell::default(),
            is_ending: Cell::default(),
            gestures: Cell::default(),
            is_given: Cell::default(),
            clipboard: clipboard::Clipboard::default(),
        };
        (this, shared)
    }

    pub(crate) fn proxy(&self) -> EventLoopProxy {
        EventLoopProxy::new(Arc::new(Waker(Arc::clone(&self.shared))))
    }

    /// Runs until the app ends.
    pub(crate) fn run(&self, app: &mut (impl ApplicationHandler + Extras)) {
        app.new_events(self, StartCause::Init);
        app.resumed(self);
        app.about_to_wait(self);
        while !self.is_ending.get() {
            let start = Instant::now();
            let until = match self.control_flow.get() {
                ControlFlow::Poll => Some(start),
                ControlFlow::Wait => None,
                ControlFlow::WaitUntil(until) => Some(until),
            };
            let work = self.shared.queue.next(until, self.shared.is_shown());
            let cause = match until {
                Some(until) if Instant::now() >= until => StartCause::ResumeTimeReached {
                    start,
                    requested_resume: until,
                },
                until => StartCause::WaitCancelled {
                    start,
                    requested_resume: until,
                },
            };
            app.new_events(self, cause);
            for event in work.events {
                self.pass(event, app);
            }
            if work.is_woken {
                app.proxy_wake_up(self);
                self.clipboard.deliver(self, app);
            }
            if self.shared.is_shown() && self.shared.queue.takes_draw() {
                app.window_event(self, WINDOW, WindowEvent::RedrawRequested);
            }
            app.about_to_wait(self);
        }
        app.destroy_surfaces(self);
        self.shared.hide();
    }

    fn pass(&self, event: Event, app: &mut (impl ApplicationHandler + Extras)) {
        match event {
            Event::Shown(canvas, size) => {
                self.shared.show(canvas, size);
                app.can_create_surfaces(self);
                app.window_event(self, WINDOW, WindowEvent::SurfaceResized(size.into()));
            }
            Event::Resized(width, height) => {
                self.shared.resize(width, height);
                let size = PhysicalSize::new(width, height);
                app.window_event(self, WINDOW, WindowEvent::SurfaceResized(size));
                app.covered(self.shared.room());
            }
            Event::Hidden(done) => {
                app.destroy_surfaces(self);
                self.shared.hide();
                // Java waits no longer if it takes too long, and then nobody hears this.
                let _ = done.send(());
            }
            Event::Finger(finger) => self.touch(finger, app),
            Event::Wheel { x, y, across, down } => {
                self.move_mouse(x, y, app);
                app.window_event(
                    self,
                    WINDOW,
                    WindowEvent::MouseWheel {
                        device_id: None,
                        delta: MouseScrollDelta::LineDelta(across, down),
                        phase: TouchPhase::Moved,
                        source: ScrollSource::Wheel,
                    },
                );
            }
            Event::Key(key) => {
                let modifiers = keys::modifiers(key.modifiers).into();
                app.window_event(self, WINDOW, WindowEvent::ModifiersChanged(modifiers));
                app.window_event(
                    self,
                    WINDOW,
                    WindowEvent::KeyboardInput {
                        device_id: None,
                        event: keys::event(key),
                        is_synthetic: false,
                    },
                );
            }
            Event::Edit(edit) => app.edit(self, edit),
            Event::Spoken(wish) => app.spoken(self, wish),
            Event::Covered(covered) => {
                self.shared.set_covered(covered);
                app.covered(self.shared.room());
                self.shared.queue.draw();
            }
            Event::Density(density) => {
                self.shared.set_density(density);
                // The size is told by itself if it changes too.
                let size = Arc::new(std::sync::Mutex::new(PhysicalSize::default()));
                app.window_event(
                    self,
                    WINDOW,
                    WindowEvent::ScaleFactorChanged {
                        scale_factor: density,
                        surface_size_writer: SurfaceSizeWriter::new(Arc::downgrade(&size)),
                    },
                );
            }
            Event::Focus(has_focus) => {
                self.shared.set_focus(has_focus);
                app.window_event(self, WINDOW, WindowEvent::Focused(has_focus));
            }
        }
    }

    fn move_mouse(&self, x: f32, y: f32, app: &mut impl ApplicationHandler) {
        app.window_event(
            self,
            WINDOW,
            WindowEvent::PointerMoved {
                device_id: None,
                position: PhysicalPosition::new(x.into(), y.into()),
                primary: true,
                source: PointerSource::Mouse,
            },
        );
    }

    /// Whether what this finger does is for the app.
    fn is_ours(&self, finger: Finger, app: &mut impl Extras) -> bool {
        match finger.gesture {
            Gesture::First => {
                let gesture = self.gestures.get();
                self.gestures.set(gesture.wrapping_add(1));
                self.is_given.set(app.give(gesture, finger.x, finger.y));
            }
            Gesture::Again => self.is_given.set(false),
            _ => {}
        }
        !self.is_given.get()
    }

    fn touch(&self, finger: Finger, app: &mut (impl ApplicationHandler + Extras)) {
        if !finger.is_mouse && !self.is_ours(finger, app) {
            return;
        }
        let position = PhysicalPosition::new(finger.x.into(), finger.y.into());
        let mut say = |event| app.window_event(self, WINDOW, event);
        let state = match finger.gesture {
            Gesture::First | Gesture::Down | Gesture::Again => ElementState::Pressed,
            Gesture::Move | Gesture::Up | Gesture::Cancel => ElementState::Released,
        };
        let is_down = state.is_pressed();
        if finger.is_mouse {
            if finger.gesture == Gesture::Move {
                return self.move_mouse(finger.x, finger.y, app);
            }
            return say(WindowEvent::PointerButton {
                device_id: None,
                state,
                position,
                primary: true,
                button: ButtonSource::Mouse(if finger.is_second {
                    MouseButton::Right
                } else {
                    MouseButton::Left
                }),
                is_macos_activation_click: false,
            });
        }

        // The numbers are given anew, from none on.
        let Ok(id) = usize::try_from(finger.id) else {
            return;
        };
        let (finger_id, primary) = (FingerId::from_raw(id), id == 0);
        let force = Some(Force::Normalized(finger.pressure.into()));
        if finger.gesture == Gesture::Move {
            return say(WindowEvent::PointerMoved {
                device_id: None,
                position,
                primary,
                source: PointerSource::Touch { finger_id, force },
            });
        }
        let kind = PointerKind::Touch(finger_id);
        if is_down {
            say(WindowEvent::PointerEntered {
                device_id: None,
                position,
                primary,
                kind: kind.clone(),
            });
        }
        if finger.gesture != Gesture::Cancel {
            say(WindowEvent::PointerButton {
                device_id: None,
                state,
                position,
                primary,
                button: ButtonSource::Touch { finger_id, force },
                is_macos_activation_click: false,
            });
        }
        if !is_down {
            say(WindowEvent::PointerLeft {
                device_id: None,
                position: Some(position),
                primary,
                kind,
            });
        }
    }
}

impl ActiveEventLoop for Loop {
    fn create_proxy(&self) -> EventLoopProxy {
        self.proxy()
    }

    fn create_window(&self, _: WindowAttributes) -> Result<Box<dyn Window>, CreateWindowError> {
        Ok(Box::new(View(Arc::clone(&self.shared))))
    }

    fn create_custom_cursor(
        &self,
        _: CustomCursorSource,
    ) -> Result<CustomCursor, CustomCursorError> {
        Err(CustomCursorError::NotSupported)
    }

    fn available_monitors(&self) -> Box<dyn Iterator<Item = MonitorHandle>> {
        Box::new(std::iter::empty())
    }

    fn primary_monitor(&self) -> Option<MonitorHandle> {
        None
    }

    fn listen_device_events(&self, _: DeviceEvents) {}

    fn system_theme(&self) -> Option<Theme> {
        None
    }

    fn set_control_flow(&self, control_flow: ControlFlow) {
        self.control_flow.set(control_flow);
    }

    fn control_flow(&self) -> ControlFlow {
        self.control_flow.get()
    }

    fn exit(&self) {
        self.is_ending.set(true);
    }

    fn exiting(&self) -> bool {
        self.is_ending.get()
    }

    fn owned_display_handle(&self) -> OwnedDisplayHandle {
        OwnedDisplayHandle::new(Arc::new(Display))
    }

    fn rwh_06_handle(&self) -> &dyn HasDisplayHandle {
        &Display
    }

    fn clipboard(&self) -> Result<Option<DataTransferId>, TransferError> {
        Ok(Some(clipboard::ID))
    }

    fn set_clipboard(&self, data: Box<dyn DataTransferSend>) -> Result<(), TransferError> {
        clipboard::set(&*data)
    }

    fn fetch_data_transfer(
        &self,
        _: DataTransferId,
        _: &dyn TransferType,
    ) -> Result<AsyncRequestSerial, TransferError> {
        let serial = self.clipboard.ask();
        self.shared.queue.wake();
        Ok(serial)
    }
}
