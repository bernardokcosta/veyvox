use std::{collections::BTreeMap, sync::Arc};

use parking_lot::Mutex;
use tray_icon::menu::{
    self, IsMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu,
    accelerator::Accelerator,
};

/// What makes the names of these lines other ones than those of the icon.
const OWN: &str = "app-";

/// Something that macOS does by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemLine {
    /// A window about the app.
    About,
    /// Hides the app.
    Hide,
    /// Hides all others.
    HideOthers,
    /// Shows all apps.
    ShowAll,
    /// Gives the window the whole screen, or takes it back.
    FullScreen,
    /// Puts the window into the Dock.
    Minimize,
    /// Makes the window large, or as it was.
    Zoom,
    /// Brings all windows of the app to the front.
    Front,
}

/// A line of a menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Line<A> {
    /// Something that the app does.
    Action {
        /// What.
        action: A,
        /// What people read.
        label: String,
        /// The keys for it, such as `Cmd+Q`.
        keys: Option<&'static str>,
        /// Whether it can be chosen now.
        is_enabled: bool,
    },
    /// Something that macOS does, and what people read.
    System(SystemLine, String),
    /// A line between two groups.
    Separator,
}

/// One of the menus beside each other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section<A> {
    /// What people read. macOS writes the name of the app on the first one.
    pub label: String,
    /// What is in it.
    pub lines: Vec<Line<A>>,
    /// Whether macOS adds what it can do with windows.
    pub is_for_windows: bool,
}

struct Actions<A> {
    all: BTreeMap<u32, A>,
    last: u32,
}

/// The menu at the top of the screen.
pub struct AppMenu<A> {
    actions: Arc<Mutex<Actions<A>>>,
    /// What is on the screen has to be kept.
    shown: Option<Menu>,
}

impl<A: Copy + Send + 'static> AppMenu<A> {
    /// Nothing shows yet. `used` must not wait.
    pub fn new(used: impl Fn(A) + Send + Sync + 'static) -> Self {
        let actions = Arc::new(Mutex::new(Actions {
            all: BTreeMap::new(),
            last: 0,
        }));
        let known = Arc::clone(&actions);
        // All menus of a program share one place for this.
        let previous = MenuEvent::set_event_handler(None);
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            let number = event.id.0.strip_prefix(OWN).and_then(|it| it.parse().ok());
            if let Some(number) = number {
                let action = known.lock().all.get(&number).copied();
                if let Some(action) = action {
                    used(action);
                }
            } else if let Some(previous) = &previous {
                previous(event);
            }
        })));
        Self {
            actions,
            shown: None,
        }
    }

    /// Shows these. Only on the main thread, and after the event loop began.
    pub fn set(&mut self, sections: Vec<Section<A>>) {
        self.actions.lock().all.clear();
        match self.build(sections) {
            Ok(menu) => self.shown = Some(menu),
            Err(error) => tracing::warn!(%error, "the menu stays as it was"),
        }
    }

    fn build(&self, sections: Vec<Section<A>>) -> menu::Result<Menu> {
        let menu = Menu::new();
        let mut windows = None;
        for section in sections {
            let part = Submenu::new(&section.label, true);
            for line in section.lines {
                part.append(&*self.line(line))?;
            }
            menu.append(&part)?;
            if section.is_for_windows {
                windows = Some(part);
            }
        }
        menu.init_for_nsapp();
        if let Some(windows) = windows {
            windows.set_as_windows_menu_for_nsapp();
        }
        Ok(menu)
    }

    fn line(&self, line: Line<A>) -> Box<dyn IsMenuItem> {
        match line {
            Line::Action {
                action,
                label,
                keys,
                is_enabled,
            } => {
                let number = {
                    let mut actions = self.actions.lock();
                    actions.last += 1;
                    let number = actions.last;
                    actions.all.insert(number, action);
                    number
                };
                let keys = keys.and_then(|keys| keys.parse::<Accelerator>().ok());
                let name = format!("{OWN}{number}");
                Box::new(MenuItem::with_id(name, label, is_enabled, keys))
            }
            Line::System(line, label) => {
                let label = Some(label.as_str());
                Box::new(match line {
                    SystemLine::About => PredefinedMenuItem::about(label, None),
                    SystemLine::Hide => PredefinedMenuItem::hide(label),
                    SystemLine::HideOthers => PredefinedMenuItem::hide_others(label),
                    SystemLine::ShowAll => PredefinedMenuItem::show_all(label),
                    SystemLine::FullScreen => PredefinedMenuItem::fullscreen(label),
                    SystemLine::Minimize => PredefinedMenuItem::minimize(label),
                    SystemLine::Zoom => PredefinedMenuItem::maximize(label),
                    SystemLine::Front => PredefinedMenuItem::bring_all_to_front(label),
                })
            }
            Line::Separator => Box::new(PredefinedMenuItem::separator()),
        }
    }
}
