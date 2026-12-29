//! Which screens and windows there are, and what is on them.

use x11rb::protocol::{
    randr::ConnectionExt as _,
    xproto::{AtomEnum, ConnectionExt as _, MapState, Window, WindowClass},
};

use super::{
    Result,
    display::{Area, Display},
    failed,
    grab::Grabber,
    icon::icon,
    unreachable,
};
use crate::{Image, Problem, Size, Source, SourceKind};

/// The size of the pictures that show what is on a source.
const THUMBNAIL: Size = Size::new(320, 180);
/// How many windows there can be, and how long a title.
const MOST_WINDOWS: u32 = 4096;
const LONGEST_TITLE: u32 = 256;
/// What a window can be, or how it can be. Few have more than one.
const MOST_NAMES: u32 = 32;

const SCREEN: &str = "screen:";
const WINDOW: &str = "window:";

/// Where to capture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Place {
    /// A screen by its name.
    Screen(String),
    Window(Window),
}

impl Place {
    pub(super) fn of(id: &str) -> Option<Self> {
        if let Some(name) = id.strip_prefix(SCREEN) {
            return Some(Self::Screen(name.into()));
        }
        id.strip_prefix(WINDOW)?.parse().ok().map(Self::Window)
    }
}

/// Everything that can be captured, with what is on it.
pub(in crate::system::linux) fn sources() -> std::result::Result<Vec<Source>, Problem> {
    let display = Display::open().map_err(|error| unreachable(&error))?;
    let mut grabber = Grabber::default();
    let mut all = Vec::new();
    for screen in screens(&display).map_err(|error| failed(&error))? {
        all.push(Source {
            id: format!("{SCREEN}{}", screen.name),
            name: String::new(),
            kind: SourceKind::Screen,
            thumbnail: on_screen(&display, &mut grabber, screen.area),
            icon: None,
        });
    }
    for window in windows(&display).map_err(|error| failed(&error))? {
        // It can be gone by now.
        let Some(name) = title(&display, window) else {
            continue;
        };
        all.push(Source {
            id: format!("{WINDOW}{window}"),
            name,
            kind: SourceKind::Window,
            thumbnail: on_window(&display, &mut grabber, window),
            icon: icon(&display, window),
        });
    }
    Ok(all)
}

pub(super) struct ScreenPlace {
    pub(super) name: String,
    pub(super) area: Area,
}

/// All screens, the main one first.
pub(super) fn screens(display: &Display) -> Result<Vec<ScreenPlace>> {
    let (connection, root) = (&display.connection, display.root());
    let mut found = Vec::new();
    if display.can.monitors {
        let mut monitors = connection.randr_get_monitors(root, true)?.reply()?.monitors;
        monitors.sort_by_key(|one| (!one.primary, one.x, one.y));
        for one in monitors {
            let name = connection.get_atom_name(one.name)?.reply()?.name;
            found.push(ScreenPlace {
                name: String::from_utf8_lossy(&name).into_owned(),
                area: Area {
                    x: one.x,
                    y: one.y,
                    width: one.width,
                    height: one.height,
                },
            });
        }
    }
    if found.is_empty() {
        // Old servers only know the whole desktop.
        let whole = connection.get_geometry(root)?.reply()?;
        found.push(ScreenPlace {
            name: "all".into(),
            area: Area {
                x: 0,
                y: 0,
                width: whole.width,
                height: whole.height,
            },
        });
    }
    Ok(found)
}

/// The windows that somebody would know, the front one first.
fn windows(display: &Display) -> Result<Vec<Window>> {
    let (atoms, root) = (&display.atoms, display.root());
    let mut all = display.numbers(root, atoms._NET_CLIENT_LIST_STACKING, MOST_WINDOWS);
    if all.is_empty() {
        all = display.numbers(root, atoms._NET_CLIENT_LIST, MOST_WINDOWS);
    }
    if all.is_empty() {
        // Nobody manages windows here: all that are on the desktop itself.
        all = display.connection.query_tree(root)?.reply()?.children;
    }
    // From the lowest to the highest.
    all.reverse();
    all.retain(|&window| is_known(display, window));
    Ok(all)
}

fn is_known(display: &Display, window: Window) -> bool {
    let atoms = &display.atoms;
    let shown = display.connection.get_window_attributes(window);
    let is_shown = shown.is_ok_and(|asked| {
        asked.reply().is_ok_and(|about| {
            about.map_state == MapState::VIEWABLE && about.class == WindowClass::INPUT_OUTPUT
        })
    });
    let has = |name, any: [u32; 2]| {
        let said = display.numbers(window, name, MOST_NAMES);
        said.iter().any(|one| any.contains(one))
    };
    is_shown
        && !has(
            atoms._NET_WM_WINDOW_TYPE,
            [
                atoms._NET_WM_WINDOW_TYPE_DESKTOP,
                atoms._NET_WM_WINDOW_TYPE_DOCK,
            ],
        )
        && !has(
            atoms._NET_WM_STATE,
            [atoms._NET_WM_STATE_HIDDEN, atoms._NET_WM_STATE_SKIP_TASKBAR],
        )
}

/// What a window is called. `None` if nobody would know it.
fn title(display: &Display, window: Window) -> Option<String> {
    let said = |name: u32, kind: u32| {
        let asked = display
            .connection
            .get_property(false, window, name, kind, 0, LONGEST_TITLE);
        Some(asked.ok()?.reply().ok()?.value).filter(|value| !value.is_empty())
    };
    let atoms = &display.atoms;
    let title = said(atoms._NET_WM_NAME, atoms.UTF8_STRING)
        .or_else(|| said(AtomEnum::WM_NAME.into(), AtomEnum::ANY.into()))?;
    let title = String::from_utf8_lossy(&title).trim().to_owned();
    (!title.is_empty()).then_some(title)
}

fn on_screen(display: &Display, grabber: &mut Grabber, area: Area) -> Option<Image> {
    let order = display.order(display.root_visual())?;
    let seen = grabber.grab(display, display.root(), area).ok()?;
    Some(seen.pixels(order).image(THUMBNAIL))
}

fn on_window(display: &Display, grabber: &mut Grabber, window: Window) -> Option<Image> {
    let connection = &display.connection;
    let visual = connection.get_window_attributes(window).ok()?;
    let order = display.order(visual.reply().ok()?.visual)?;
    let area = area_of(display, window).ok()?;
    if !display.can.composite {
        let seen = grabber.grab(display, window, Area { x: 0, y: 0, ..area });
        return Some(seen.ok()?.pixels(order).image(THUMBNAIL));
    }

    let whole = display.whole(window).ok()?;
    let seen = grabber.grab(display, whole, area);
    let image = seen.ok().map(|one| one.pixels(order).image(THUMBNAIL));
    connection.free_pixmap(whole).ok()?.ignore_error();
    image
}

/// Where a window is in all there is of it: after its border.
pub(super) fn area_of(display: &Display, window: Window) -> Result<Area> {
    let about = display.connection.get_geometry(window)?.reply()?;
    let border = i16::try_from(about.border_width).unwrap_or_default();
    Ok(Area {
        x: border,
        y: border,
        width: about.width,
        height: about.height,
    })
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::a_screen("screen:HDMI-1", Some(Place::Screen("HDMI-1".into())))]
    #[case::a_window("window:4194305", Some(Place::Window(4_194_305)))]
    #[case::no_number("window:x", None)]
    #[case::something_else("HDMI-1", None)]
    fn an_id_says_where_to_capture(#[case] id: &str, #[case] expected: Option<Place>) {
        assert_eq!(Place::of(id), expected);
    }
}
