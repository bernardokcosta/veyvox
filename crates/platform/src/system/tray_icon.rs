//! The icon on Windows and macOS.

use std::sync::Arc;

use tray_icon::{
    MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{ContextMenu, Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

use super::icon::tray_picture;
use crate::{
    identity::Identity,
    tray::{Hear, Line},
};

/// On a Mac every icon in the menu bar opens its menu.
const OPENS_MENU: bool = cfg!(target_os = "macos");

pub(crate) type Error = Box<dyn std::error::Error>;

pub(crate) struct Shown(TrayIcon);

impl Shown {
    pub(crate) fn new(identity: &Identity, lines: Vec<Line>, hear: Hear) -> Result<Self, Error> {
        let picture = tray_picture();
        let picture = tray_icon::Icon::from_rgba(picture.pixels, picture.size, picture.size)?;
        let icon = TrayIconBuilder::new()
            .with_tooltip(&identity.name)
            .with_menu(menu(lines)?)
            .with_menu_on_left_click(OPENS_MENU);
        #[cfg(target_os = "macos")]
        let icon = icon.with_icon_templated(picture);
        #[cfg(windows)]
        let icon = icon.with_icon(picture);
        let icon = icon.build()?;
        let clicked = Hear::clone(&hear);
        TrayIconEvent::set_event_handler(Some(move |event| {
            let is_click = matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            );
            if is_click && !OPENS_MENU {
                clicked(None);
            }
        }));
        on_menu(move |number| hear(Some(number)));
        Ok(Self(icon))
    }

    pub(crate) fn set(&self, lines: Vec<Line>) {
        match menu(lines) {
            Ok(menu) => self.0.set_menu(Some(menu)),
            Err(error) => tracing::warn!(%error, "the menu of the icon stays as it was"),
        }
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        TrayIconEvent::set_event_handler(None::<fn(TrayIconEvent)>);
    }
}

/// Hears about lines whose name is a number. All menus of a program share one place for
/// this, so whoever heard about others still does.
fn on_menu(hear: impl Fn(i32) + Send + Sync + 'static) {
    let previous = MenuEvent::set_event_handler(None);
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        if let Ok(number) = event.id.0.parse() {
            hear(number);
        } else if let Some(previous) = &previous {
            previous(event);
        }
    })));
}

fn menu(lines: Vec<Line>) -> Result<Box<dyn ContextMenu>, Error> {
    let menu = Menu::new();
    for line in lines {
        match line {
            Line::Action {
                number,
                label,
                is_enabled,
            } => {
                // An `&` would underline the letter after it.
                let label = label.replace('&', "&&");
                let item = MenuItem::with_id(number.to_string(), label, is_enabled, None);
                menu.append(&item)?;
            }
            Line::Separator { .. } => menu.append(&PredefinedMenuItem::separator())?,
        }
    }
    Ok(Box::new(menu))
}
