//! The window.

use std::{
    cell::Cell,
    panic::{AssertUnwindSafe, catch_unwind},
    process,
    rc::Rc,
    sync::Arc,
};

use anyhow::Context as _;
use blitz_shell::{BlitzShellProxy, WindowConfig};
use dioxus::prelude::*;
use dioxus_native::{
    DioxusNativeApplication, WindowAttributes, use_window, use_window_event,
    winit::{
        event::WindowEvent,
        event_loop::{ControlFlow, DeviceEvents, EventLoop},
        icon::{Icon, RgbaIcon},
    },
};
use veyvox_call::player::ARGUMENT;
use veyvox_native::{
    calls::Calls,
    films::Cinema,
    page::{Page, document, renderer},
    resources::Resources,
};
use veyvox_platform::{autostart::HIDDEN, pictures, power};
use veyvox_ui::{Call, Engine, Films, Host, Pages};

use crate::{
    computer::{Computer, open_link},
    pages::{Reader, Shelf},
    programs::media,
    recovery::{self, Journal, Life, Restart, restart::CHOOSE_SERVER},
    shell::{LEAST_SIZE, Order, Orders, Shell},
    system::{Start, System},
};

/// Opens the window, draws it once and ends. Packages are tried with this: it fails if the
/// computer lacks something that the app needs, and nobody has to close the window.
pub(crate) const ONCE: &str = "--once";
/// How many pixels the icon of the window has at most. The system makes it smaller.
const ICON: u32 = 256;

/// The programs beside this one.
pub(crate) struct Programs {
    calls: Rc<Calls>,
    films: Rc<Cinema>,
    pages: Rc<Reader>,
}

impl Programs {
    /// Needs a tokio runtime. None runs before somebody needs it. `shelf` is where the
    /// engine for pages is.
    pub(crate) fn new(has_card: bool, shelf: Shelf) -> Self {
        Self {
            calls: Rc::new(Calls::new(
                has_card,
                media(std::process::id().to_string()),
                power::uptime,
            )),
            films: Rc::new(Cinema::new(has_card, media(ARGUMENT))),
            pages: Rc::new(Reader::new(has_card, shelf)),
        }
    }
}

/// The app, with everything that it asks for.
pub(crate) fn app(
    page: fn() -> Element,
    computer: &Rc<Computer>,
    programs: &Programs,
) -> VirtualDom {
    let page = VirtualDom::new(page);
    page.provide_root_context(Rc::clone(computer));
    page.provide_root_context(Rc::clone(computer) as Rc<dyn Host>);
    page.provide_root_context(Rc::clone(&programs.calls));
    page.provide_root_context(Rc::clone(&programs.calls) as Rc<dyn Engine>);
    page.provide_root_context(Rc::clone(&programs.films));
    page.provide_root_context(Rc::clone(&programs.films) as Rc<dyn Films>);
    page.provide_root_context(Rc::clone(&programs.pages));
    page.provide_root_context(Rc::clone(&programs.pages) as Rc<dyn Pages>);
    page
}

/// What tells windows of everything.
pub(crate) fn event_loop() -> anyhow::Result<EventLoop> {
    let event_loop = EventLoop::builder()
        .build()
        .context("cannot open windows here")?;
    event_loop.set_control_flow(ControlFlow::Wait);
    Ok(event_loop)
}

/// Opens the window, or only the icon beside the clock, and comes back when somebody quits,
/// with what to start then. If the app fails meanwhile, another one takes its place.
/// Needs a tokio runtime. Fails if there is no display.
pub(crate) fn open(
    computer: Computer,
    programs: Programs,
    resources: Resources,
    start: Start,
    journal: &Journal,
) -> anyhow::Result<Option<Restart>> {
    let computer = Rc::new(computer);
    let event_loop = event_loop()
        // Nothing is wrong with the app.
        .inspect_err(|_| journal.end())?;
    // Windows tells one part of a program about the keyboard, and that is the one for keys
    // in other windows.
    event_loop.listen_device_events(DeviceEvents::Never);
    let (orders, given) = Orders::new(event_loop.create_proxy());
    let starts_hidden = start.arguments.iter().any(|it| it == HIDDEN);
    let choice = start.arguments.iter().any(|it| it == CHOOSE_SERVER);
    if choice {
        computer.system.calls.tell(Call::ChooseServer);
    }
    computer.system.set_visible(!starts_hidden);
    let is_trial = start.arguments.iter().any(|it| it == ONCE);
    computer.updater.begin(!starts_hidden && !is_trial, {
        let orders = orders.clone();
        move || orders.give(Order::Quit)
    });
    let trial = is_trial.then(|| Rc::new(Cell::new(false)));
    System::begin(&computer, orders, start);
    let life = Life::new(journal.clone(), computer.system.pulse.clone());
    life.guard(computer.files.clone(), computer.system.view());
    let (proxy, events) = BlitzShellProxy::new(event_loop.create_proxy());
    let page = app(Window, &computer, &programs);
    page.provide_root_context(life);
    let document = document(page, resources, open_link);
    let place = Shell::last_place(&computer);
    let attributes = WindowAttributes::default()
        .with_title(computer.identity.name.as_str())
        .with_surface_size(place.size())
        .with_min_surface_size(LEAST_SIZE)
        .with_window_icon(icon())
        // It shows once it is where it belongs.
        .with_visible(false);
    let attributes = for_system(attributes, &event_loop, &computer);
    let window = WindowConfig::with_attributes(Box::new(document), renderer(None), attributes);

    let page = DioxusNativeApplication::new(proxy, events, window);
    let hands = programs.pages.hands();
    let shell = Shell::new(
        page,
        Rc::clone(&computer),
        hands,
        given,
        place,
        starts_hidden,
    );
    let shell = match &trial {
        Some(is_drawn) => shell.ending_once_drawn(Rc::clone(is_drawn)),
        None => shell,
    };
    // Nothing of it is used after it failed, but what was kept has to be on the disk.
    let end = catch_unwind(AssertUnwindSafe(|| event_loop.run_app(shell)));
    computer.files.finish();
    if let Some(is_drawn) = trial {
        if !is_drawn.get() || !matches!(end, Ok(Ok(()))) {
            tracing::error!(?end, "the window went away without a picture");
            process::exit(1);
        }
        journal.end();
        return Ok(None);
    }
    if !matches!(end, Ok(Ok(()))) {
        tracing::error!(?end, "the window failed");
        recovery::fail(journal, !computer.system.is_visible());
    }

    journal.end();
    // They end before anything is installed: they are a part of the app.
    drop(programs);
    Ok(computer.updater.finish().map(Restart::updated))
}

pub(crate) fn icon() -> Option<Icon> {
    let picture = pictures::app(ICON);
    let icon = RgbaIcon::new(picture.pixels, picture.size, picture.size);
    icon.inspect_err(|error| tracing::error!(%error, "the window has no icon"))
        .ok()
        .map(Icon::from)
}

/// The taskbar takes a larger icon than the window has.
#[cfg(windows)]
fn for_system(
    attributes: WindowAttributes,
    _event_loop: &EventLoop,
    _computer: &Computer,
) -> WindowAttributes {
    use dioxus_native::winit::platform::windows::WindowAttributesWindows;

    let own = WindowAttributesWindows::default()
        .with_taskbar_icon(icon())
        // It keeps its shadow and round corners without a bar of the system.
        .with_undecorated_shadow(true);
    attributes
        .with_decorations(false)
        .with_platform_attributes(Box::new(own))
}

/// The desktop finds the name and the icon of the app by its id.
#[cfg(target_os = "linux")]
fn for_system(
    attributes: WindowAttributes,
    event_loop: &EventLoop,
    computer: &Computer,
) -> WindowAttributes {
    use dioxus_native::winit::platform::{
        wayland::{EventLoopExtWayland as _, WindowAttributesWayland},
        x11::WindowAttributesX11,
    };

    let attributes = attributes.with_decorations(false);
    let id = computer.identity.id.as_str();
    if event_loop.is_wayland() {
        let own = WindowAttributesWayland::default().with_name(id, id);
        attributes.with_platform_attributes(Box::new(own))
    } else {
        let own = WindowAttributesX11::default().with_name(id, id);
        attributes.with_platform_attributes(Box::new(own))
    }
}

/// macOS knows the name and the icon from the bundle. Its three buttons lie on the bar of the
/// app.
#[cfg(target_os = "macos")]
fn for_system(
    attributes: WindowAttributes,
    _event_loop: &EventLoop,
    _computer: &Computer,
) -> WindowAttributes {
    use dioxus_native::winit::platform::macos::WindowAttributesMacOS;

    let own = WindowAttributesMacOS::default()
        .with_titlebar_transparent(true)
        .with_title_hidden(true)
        .with_fullsize_content_view(true);
    attributes.with_platform_attributes(Box::new(own))
}

/// The user interface, once there is a window that says which colours the system uses.
#[component]
fn Window() -> Element {
    let window = use_window();
    let computer = use_hook(|| {
        let computer = consume_context::<Rc<Computer>>();
        let of_calls = Arc::clone(&window);
        consume_context::<Rc<Calls>>().on_picture(move || of_calls.request_redraw());
        let of_films = Arc::clone(&window);
        consume_context::<Rc<Cinema>>().on_picture(move || of_films.request_redraw());
        consume_context::<Rc<Reader>>().set_window(&window);
        computer.set_window(window);
        computer
    });
    let life = use_hook(consume_context::<Life>);
    use_future(move || life.clone().go_on());
    use_window_event(move |event, _| {
        if let WindowEvent::ThemeChanged(theme) = event {
            computer.set_theme(*theme);
        }
    });
    rsx! {
        Page {}
    }
}
