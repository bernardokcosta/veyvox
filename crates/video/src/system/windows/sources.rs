//! Which screens and windows there are, and what is on them.

use std::{mem, slice};

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, RECT, WPARAM},
        Graphics::{
            Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
            Gdi::{
                BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection,
                DIB_RGB_COLORS, DeleteDC, DeleteObject, EnumDisplayMonitors, GetDC,
                GetMonitorInfoW, HALFTONE, HBITMAP, HDC, HGDIOBJ, HMONITOR, MONITORINFO,
                MONITORINFOEXW, ReleaseDC, SRCCOPY, SelectObject, SetStretchBltMode, StretchBlt,
            },
        },
        Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow},
        UI::WindowsAndMessaging::{
            DI_NORMAL, DrawIconEx, EnumWindows, GCLP_HICON, GCLP_HICONSM, GW_OWNER, GWL_EXSTYLE,
            GetClassLongPtrW, GetClassNameW, GetWindow, GetWindowLongPtrW, GetWindowTextW, HICON,
            ICON_BIG, IsHungAppWindow, IsIconic, IsWindow, IsWindowVisible, PW_RENDERFULLCONTENT,
            SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_GETICON, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
        },
    },
    core::BOOL,
};

use crate::{Image, Problem, Size, Source, SourceKind};

/// The size of the pictures that show what is on a source.
const THUMBNAIL: Size = Size::new(320, 180);
/// The size of the icons of programs.
const ICON: Size = Size::new(32, 32);
/// How long a program may take to say what its icon is, in milliseconds.
const ICON_PATIENCE: u32 = 50;
/// Windows of the desktop itself.
const DESKTOP: [&str; 3] = ["Progman", "WorkerW", "Button"];

const SCREEN: &str = "screen:";
const WINDOW: &str = "window:";

/// Where to capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    Screen(HMONITOR),
    Window(HWND),
}

/// The place of a source, if it is still there.
pub(super) fn find(id: &str) -> Option<Place> {
    if let Some(name) = id.strip_prefix(SCREEN) {
        let mut screens = screens().into_iter();
        return screens
            .find_map(|screen| (screen.name == name).then_some(Place::Screen(screen.handle)));
    }

    let number: usize = id.strip_prefix(WINDOW)?.parse().ok()?;
    let window = HWND(number as *mut _);
    // SAFETY: it takes a number, which may be of no window.
    unsafe { IsWindow(Some(window)) }
        .as_bool()
        .then_some(Place::Window(window))
}

/// Everything that can be captured, with what is on it.
pub(crate) fn sources() -> Result<Vec<Source>, Problem> {
    let screens = screens().into_iter().map(|screen| Source {
        id: format!("{SCREEN}{}", screen.name),
        name: String::new(),
        kind: SourceKind::Screen,
        thumbnail: screen.thumbnail(),
        icon: None,
    });
    let windows = windows().into_iter().map(|window| Source {
        id: format!("{WINDOW}{}", window.0.0 as usize),
        name: window.title(),
        kind: SourceKind::Window,
        thumbnail: window.thumbnail(),
        icon: window.icon(),
    });
    let all: Vec<Source> = screens.chain(windows).collect();
    if all.is_empty() {
        return Err(Problem::Missing);
    }
    Ok(all)
}

struct ScreenPlace {
    handle: HMONITOR,
    name: String,
    area: RECT,
    is_primary: bool,
}

/// What `MONITORINFO` says of the main screen.
const PRIMARY: u32 = 1;

/// All screens, the main one first.
fn screens() -> Vec<ScreenPlace> {
    unsafe extern "system" fn add(screen: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        // SAFETY: it is the list of below, which waits for this to end.
        unsafe { (*(list.0 as *mut Vec<HMONITOR>)).push(screen) };
        true.into()
    }

    let mut handles: Vec<HMONITOR> = Vec::new();
    // SAFETY: the list lives until the call returns, and nothing else uses it meanwhile.
    let _ =
        unsafe { EnumDisplayMonitors(None, None, Some(add), LPARAM(&raw mut handles as isize)) };
    let mut found: Vec<ScreenPlace> = handles
        .into_iter()
        .filter_map(|handle| {
            let mut about = MONITORINFOEXW::default();
            about.monitorInfo.cbSize = size(&about);
            // SAFETY: the place is as large as it says, and lives until the call returns.
            let known = unsafe { GetMonitorInfoW(handle, (&raw mut about).cast::<MONITORINFO>()) };
            known.as_bool().then(|| ScreenPlace {
                handle,
                name: text(&about.szDevice),
                area: about.monitorInfo.rcMonitor,
                is_primary: about.monitorInfo.dwFlags & PRIMARY != 0,
            })
        })
        .collect();
    found.sort_by(|one, other| (!one.is_primary, &one.name).cmp(&(!other.is_primary, &other.name)));
    found
}

impl ScreenPlace {
    fn thumbnail(&self) -> Option<Image> {
        let (whole, area) = (area_size(self.area), self.area);
        // SAFETY: the picture of the whole desktop can be read by every program, and is given
        // back.
        unsafe {
            let desktop = GetDC(None);
            let image = Canvas::new(whole.fit_into(THUMBNAIL)).and_then(|canvas| {
                canvas.copy(desktop, (area.left, area.top), whole)?;
                Some(canvas.image(true))
            });
            ReleaseDC(None, desktop);
            image
        }
    }
}

struct WindowPlace(HWND);

/// The windows that somebody would know, the front one first.
fn windows() -> Vec<WindowPlace> {
    unsafe extern "system" fn add(window: HWND, list: LPARAM) -> BOOL {
        // SAFETY: as for the screens.
        unsafe { (*(list.0 as *mut Vec<HWND>)).push(window) };
        true.into()
    }

    let mut handles: Vec<HWND> = Vec::new();
    // SAFETY: as for the screens.
    let _ = unsafe { EnumWindows(Some(add), LPARAM(&raw mut handles as isize)) };
    handles
        .into_iter()
        .map(WindowPlace)
        .filter(WindowPlace::is_known)
        .collect()
}

impl WindowPlace {
    fn is_known(&self) -> bool {
        let window = self.0;
        // SAFETY: they take only the number of a window, which may be gone.
        let (is_there, style, is_owned) = unsafe {
            let is_there = IsWindowVisible(window).as_bool()
                && !IsIconic(window).as_bool()
                && !IsHungAppWindow(window).as_bool();
            let style = GetWindowLongPtrW(window, GWL_EXSTYLE).cast_unsigned();
            (is_there, style, GetWindow(window, GW_OWNER).is_ok())
        };
        let has = |flag: u32| style & flag as usize != 0;
        let is_of_app = has(WS_EX_APPWINDOW.0) || !(is_owned || has(WS_EX_TOOLWINDOW.0));
        is_there
            && is_of_app
            && !self.is_cloaked()
            && !DESKTOP.contains(&self.class().as_str())
            && !self.title().is_empty()
    }

    /// Whether it is on another desktop, or an app that sleeps.
    fn is_cloaked(&self) -> bool {
        let mut cloaked = 0_u32;
        // SAFETY: the place is of the size that is given, and lives until the call returns.
        let known = unsafe {
            DwmGetWindowAttribute(
                self.0,
                DWMWA_CLOAKED,
                (&raw mut cloaked).cast(),
                size(&cloaked),
            )
        };
        known.is_ok() && cloaked != 0
    }

    fn title(&self) -> String {
        let mut place = [0; 256];
        // SAFETY: the call does not write more than there is room for.
        unsafe { GetWindowTextW(self.0, &mut place) };
        text(&place)
    }

    fn class(&self) -> String {
        let mut place = [0; 64];
        // SAFETY: as above.
        unsafe { GetClassNameW(self.0, &mut place) };
        text(&place)
    }

    /// Where it is, without the invisible edges it has for the mouse.
    fn area(&self) -> RECT {
        let mut area = RECT::default();
        // SAFETY: the place is of the size that is given, and lives until the call returns.
        let _ = unsafe {
            DwmGetWindowAttribute(
                self.0,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                (&raw mut area).cast(),
                size(&area),
            )
        };
        area
    }

    fn thumbnail(&self) -> Option<Image> {
        let whole = area_size(self.area());
        let large = Canvas::new(whole)?;
        // SAFETY: the canvas lives until the call returns. A window that hangs was left out.
        let done = unsafe {
            PrintWindow(
                self.0,
                large.context,
                PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT),
            )
        };
        if !done.as_bool() {
            return None;
        }
        let small = Canvas::new(whole.fit_into(THUMBNAIL))?;
        small.copy(large.context, (0, 0), whole)?;
        Some(small.image(true))
    }

    fn icon(&self) -> Option<Image> {
        let mut told = 0;
        // SAFETY: the place lives until the calls return.
        let icon = unsafe {
            SendMessageTimeoutW(
                self.0,
                WM_GETICON,
                WPARAM(ICON_BIG as usize),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                ICON_PATIENCE,
                Some(&raw mut told),
            );
            [told, GetClassLongPtrW(self.0, GCLP_HICON)]
                .into_iter()
                .chain([GetClassLongPtrW(self.0, GCLP_HICONSM)])
                .find(|&icon| icon != 0)?
        };

        let canvas = Canvas::new(ICON)?;
        let (width, height) = (side(ICON.width), side(ICON.height));
        // SAFETY: the icon belongs to the program of the window. One that is gone is not drawn.
        unsafe {
            let icon = HICON(icon as *mut _);
            DrawIconEx(
                canvas.context,
                0,
                0,
                icon,
                width,
                height,
                0,
                None,
                DI_NORMAL,
            )
            .ok()?;
        }
        Some(canvas.image(false))
    }
}

/// A picture that Windows draws to.
struct Canvas {
    context: HDC,
    bitmap: HBITMAP,
    before: HGDIOBJ,
    pixels: *mut u8,
    size: Size,
}

const BYTES: usize = 4;

impl Canvas {
    fn new(size: Size) -> Option<Self> {
        if size.is_empty() {
            return None;
        }
        let about = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: self::size(&BITMAPINFOHEADER::default()),
                biWidth: side(size.width),
                // Otherwise the first line would be the lowest.
                biHeight: -side(size.height),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = std::ptr::null_mut();
        // SAFETY: the description and the place live until the calls return.
        unsafe {
            let context = CreateCompatibleDC(None);
            let bitmap = CreateDIBSection(
                Some(context),
                &raw const about,
                DIB_RGB_COLORS,
                &raw mut pixels,
                None,
                0,
            );
            let Ok(bitmap) = bitmap else {
                let _ = DeleteDC(context);
                return None;
            };
            Some(Self {
                before: SelectObject(context, bitmap.into()),
                context,
                bitmap,
                pixels: pixels.cast(),
                size,
            })
        }
    }

    /// Draws a part of something else, which fills this.
    fn copy(&self, from: HDC, (x, y): (i32, i32), whole: Size) -> Option<()> {
        // SAFETY: both can be drawn with, and live until the calls return.
        unsafe {
            SetStretchBltMode(self.context, HALFTONE);
            StretchBlt(
                self.context,
                0,
                0,
                side(self.size.width),
                side(self.size.height),
                Some(from),
                x,
                y,
                side(whole.width),
                side(whole.height),
                SRCCOPY,
            )
            .as_bool()
            .then_some(())
        }
    }

    /// What was drawn. Most of Windows leaves out how solid a pixel is.
    fn image(&self, is_solid: bool) -> Image {
        let length = self.size.width as usize * self.size.height as usize * BYTES;
        // SAFETY: a picture of this format has so many bytes, for as long as it is there, and
        // nothing draws to it any more.
        let pixels = unsafe { slice::from_raw_parts(self.pixels, length) };
        // Icons of old have no such number at all.
        let is_solid = is_solid
            || pixels
                .iter()
                .skip(3)
                .step_by(BYTES)
                .all(|&solid| solid == 0);
        let rgba = pixels
            .as_chunks::<BYTES>()
            .0
            .iter()
            .flat_map(|pixel| {
                let solid = if is_solid { u8::MAX } else { pixel[3] };
                // Windows draws to black, so that what is half solid is half as bright.
                let bright = |value: u8| {
                    let whole = u32::from(value) * u32::from(u8::MAX) / u32::from(solid.max(1));
                    u8::try_from(whole).unwrap_or(u8::MAX)
                };
                [bright(pixel[2]), bright(pixel[1]), bright(pixel[0]), solid]
            })
            .collect();
        Image {
            size: self.size,
            rgba,
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: both are ours, and nothing uses them afterwards.
        unsafe {
            SelectObject(self.context, self.before);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.context);
        }
    }
}

fn side(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

fn area_size(area: RECT) -> Size {
    let side = |from: i32, to: i32| to.saturating_sub(from).max(0).cast_unsigned();
    Size::new(side(area.left, area.right), side(area.top, area.bottom))
}

fn size<T>(value: &T) -> u32 {
    u32::try_from(mem::size_of_val(value)).unwrap_or_default()
}

/// The text up to its end.
fn text(place: &[u16]) -> String {
    let length = place.iter().position(|&one| one == 0);
    String::from_utf16_lossy(&place[..length.unwrap_or(place.len())])
}
