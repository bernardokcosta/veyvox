//! The thread that draws, from the start of the app to its end.

use std::{path::Path, rc::Rc, sync::Arc};

use anyhow::Context as _;
use blitz_shell::{BlitzShellEvent, BlitzShellProxy, WindowConfig};
use dioxus::prelude::*;
use dioxus_native::{CompositeAlphaMode, DioxusNativeApplication, WindowAttributes, use_window};
use veyvox_native::{
    attachments::Attachments,
    calls::Calls,
    files::Files,
    films::Cinema,
    page::{Page, document, renderer},
    resources::Resources,
    sounds::Sounds,
};
use veyvox_ui::{Engine, Films, Host, Pages};
use winit_core::{
    application::ApplicationHandler,
    event::{DeviceEvent, DeviceId, StartCause, WindowEvent},
    event_loop::ActiveEventLoop,
    window::WindowId,
};

use crate::{
    adoption,
    keyboard::Keyboard,
    media,
    pages::Reader,
    phone::{Phone, System, open_link},
    secrets::Secrets,
    spoken::Wish,
    window::{Edit, Extras, Loop, WINDOW},
};

/// Runs until the app ends. `folder` is where it keeps things, and `spare` where Android may
/// remove them when there is no room.
pub(crate) fn run(
    window: &Loop,
    system: System,
    folder: &Path,
    spare: &Path,
) -> anyhow::Result<()> {
    // Two threads carry everything that waits. The page has this one for itself.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .context("cannot start the threads")?;
    let _inside = runtime.enter();

    let files = Files::open(folder).context("there is no place to keep anything")?;
    adoption::adopt(&files, folder);
    let http = veyvox_client::link::http_client().context("cannot connect to anything")?;
    let outside = veyvox_client::link::outside_client().context("cannot connect to anything")?;
    let resources = Resources::new(http.clone(), outside.clone());
    let phone = Rc::new(Phone {
        attachments: Attachments::open(spare, media::lighter())
            .context("there is no place for files to send")?,
        files,
        http: http.clone(),
        keyboard: Keyboard::new(),
        outside,
        resources: resources.clone(),
        secrets: Secrets::new(),
        spare: spare.to_owned(),
        sounds: Sounds::open(spare).context("there is no place for sounds")?,
        system,
    });
    runtime.spawn(crate::files::hand_over(
        phone.attachments.clone(),
        Arc::clone(&phone.system.handed),
        phone.system.calls.clone(),
    ));
    let calls = Rc::new(Calls::new(false, media::calls(), uptime));
    let cinema = Rc::new(Cinema::new(false, media::films()));
    let pages = Rc::new(Reader::new(http));

    let page = VirtualDom::new(Root);
    page.provide_root_context(Rc::clone(&phone) as Rc<dyn Host>);
    page.provide_root_context(Rc::clone(&calls));
    page.provide_root_context(calls as Rc<dyn Engine>);
    page.provide_root_context(Rc::clone(&cinema));
    page.provide_root_context(cinema as Rc<dyn Films>);
    page.provide_root_context(Rc::clone(&pages) as Rc<dyn Pages>);
    let document = document(page, resources, open_link);
    let (proxy, events) = BlitzShellProxy::new(window.proxy());
    let config = WindowConfig::with_attributes(
        Box::new(document),
        // What is drawn is transparent where a page of others is seen.
        renderer(Some(CompositeAlphaMode::Transparent)),
        WindowAttributes::default(),
    );
    let page = DioxusNativeApplication::new(proxy.clone(), events, config);
    let mut shell = Shell {
        page,
        pages,
        phone,
        proxy,
    };
    window.run(&mut shell);
    shell.phone.files.finish();
    Ok(())
}

/// How long the phone runs, without the time it slept.
fn uptime() -> std::time::Duration {
    let now = rustix::time::clock_gettime(rustix::time::ClockId::Boottime);
    let seconds = u64::try_from(now.tv_sec).unwrap_or(0);
    std::time::Duration::new(seconds, u32::try_from(now.tv_nsec).unwrap_or(0))
}

/// The user interface, once there is a window.
#[component]
fn Root() -> Element {
    let window = use_window();
    use_hook(|| {
        let of_calls = Arc::clone(&window);
        consume_context::<Rc<Calls>>().on_picture(move || of_calls.request_redraw());
        consume_context::<Rc<Cinema>>().on_picture(move || window.request_redraw());
    });
    rsx! {
        Page {}
    }
}

/// What stands between the window and the page.
struct Shell {
    page: DioxusNativeApplication,
    pages: Rc<Reader>,
    phone: Rc<Phone>,
    proxy: BlitzShellProxy,
}

impl Extras for Shell {
    fn edit(&mut self, event_loop: &dyn ActiveEventLoop, edit: Edit) {
        if let Some(written) = self.phone.keyboard.wrote(edit) {
            self.proxy.send_event(BlitzShellEvent::Edited {
                window_id: WINDOW,
                text: written.text,
                selection: written.selection,
            });
            // At once: the key that sends the text may come next.
            self.page.proxy_wake_up(event_loop);
        }
    }

    fn spoken(&mut self, event_loop: &dyn ActiveEventLoop, wish: Wish) {
        self.proxy.send_event(BlitzShellEvent::Accessibility {
            window_id: WINDOW,
            data: wish,
        });
        self.page.proxy_wake_up(event_loop);
    }

    fn covered(&mut self, room: Option<f64>) {
        self.phone.set_room(room);
    }

    fn give(&mut self, gesture: u32, x: f32, y: f32) -> bool {
        self.pages.give(gesture, x, y)
    }
}

impl ApplicationHandler for Shell {
    fn new_events(&mut self, event_loop: &dyn ActiveEventLoop, cause: StartCause) {
        self.page.new_events(event_loop, cause);
    }

    fn resumed(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.page.resumed(event_loop);
    }

    fn can_create_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.page.can_create_surfaces(event_loop);
    }

    fn destroy_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.page.destroy_surfaces(event_loop);
    }

    fn proxy_wake_up(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.page.proxy_wake_up(event_loop);
    }

    fn window_event(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        if let WindowEvent::Focused(has_focus) = event {
            self.phone.set_attention(has_focus);
        }
        let is_drawn = matches!(event, WindowEvent::RedrawRequested);
        self.page.window_event(event_loop, window_id, event);
        if is_drawn {
            self.pages.follow();
        }
    }

    fn device_event(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        device_id: Option<DeviceId>,
        event: DeviceEvent,
    ) {
        self.page.device_event(event_loop, device_id, event);
    }

    fn about_to_wait(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.page.about_to_wait(event_loop);
    }
}
