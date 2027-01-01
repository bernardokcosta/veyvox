//! What a page looks like. CEF paints it here instead of in a window.

use std::{ffi::c_int, sync::Arc};

use cef::{
    AcceleratedPaintInfo, Browser, CefString, CursorInfo, CursorType, DisplayHandler,
    ImplDisplayHandler, ImplRenderHandler, LogSeverity, PaintElementType, Rect, RenderHandler,
    ScreenInfo, WrapDisplayHandler, WrapRenderHandler, rc::Rc as _, wrap_display_handler,
    wrap_render_handler,
};
use parking_lot::Mutex;
use veyvox_pages::engine::{Cursor, PageCanvas, PageId, PageNews, Place};
use veyvox_video::{Layer, Painted, Problem, Sheet, Size, Spot, Way};

use crate::{link::News, pages};

const BYTES: usize = 4;

#[cfg(not(target_os = "macos"))]
type CursorHandle = cef::sys::cef_cursor_handle_t;
/// The crate has an `NSCursor` only as bytes.
#[cfg(target_os = "macos")]
type CursorHandle = *mut u8;

/// How a page is shown.
struct State {
    canvas: PageCanvas,
    sheet: Sheet,
    cursor: Cursor,
}

/// The screen of one page.
pub(crate) struct Screen {
    id: PageId,
    news: News,
    state: Mutex<State>,
}

/// What changed about it, so that CEF has to be told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Changes {
    pub(crate) is_other_size: bool,
    pub(crate) is_other_rate: bool,
    pub(crate) is_other_way: bool,
}

const fn way(canvas: PageCanvas) -> Way {
    if canvas.in_memory {
        Way::Memory
    } else {
        Way::Card
    }
}

impl Screen {
    pub(crate) fn new(id: PageId, news: News, canvas: PageCanvas) -> Arc<Self> {
        Arc::new(Self {
            id,
            news,
            state: Mutex::new(State {
                canvas,
                sheet: Sheet::new(way(canvas)),
                cursor: Cursor::Default,
            }),
        })
    }

    pub(crate) fn canvas(&self) -> PageCanvas {
        self.state.lock().canvas
    }

    pub(crate) fn set_canvas(&self, canvas: PageCanvas) -> Changes {
        let mut state = self.state.lock();
        let before = std::mem::replace(&mut state.canvas, canvas);
        let is_other_way = before.in_memory != canvas.in_memory;
        if is_other_way {
            state.sheet.set_way(way(canvas));
        }
        Changes {
            is_other_size: (before.width, before.height) != (canvas.width, canvas.height)
                || (before.scale - canvas.scale).abs() > f64::EPSILON,
            is_other_rate: before.rate != canvas.rate,
            is_other_way,
        }
    }

    fn paint(&self, kind: PaintElementType, size: Size, painted: Painted<'_>) -> bool {
        let layer = if kind == PaintElementType::POPUP {
            Layer::Popup
        } else {
            Layer::Page
        };
        let shown = self.state.lock().sheet.paint(layer, size, painted);
        match shown {
            Ok(place) => {
                if let Some(place) = place {
                    self.news.tell(PageNews::Placed(self.id, Some(told(place))));
                }
                self.news.mention(PageNews::Picture(self.id));
                true
            }
            Err(problem) => {
                tracing::warn!(%problem, "a picture is not shown");
                problem == Problem::Failed
            }
        }
    }
}

fn told(place: veyvox_video::Place) -> Place {
    Place {
        name: place.name,
        width: place.size.width,
        height: place.size.height,
        is_on_card: place.way == Way::Card,
    }
}

/// What is seen of a page, in its own pixels.
#[expect(clippy::cast_possible_truncation, reason = "screens are small")]
fn seen(canvas: PageCanvas) -> Rect {
    let own = |pixels: u32| ((f64::from(pixels) / canvas.scale).round() as c_int).max(1);
    Rect {
        x: 0,
        y: 0,
        width: own(canvas.width),
        height: own(canvas.height),
    }
}

wrap_render_handler! {
    pub(crate) struct Painter {
        screen: Arc<Screen>,
    }

    impl RenderHandler {
        fn view_rect(&self, _browser: Option<&mut Browser>, rect: Option<&mut Rect>) {
            if let Some(rect) = rect {
                *rect = seen(self.screen.canvas());
            }
        }

        fn screen_info(
            &self,
            _browser: Option<&mut Browser>,
            screen_info: Option<&mut ScreenInfo>,
        ) -> c_int {
            let Some(info) = screen_info else {
                return 0;
            };
            let canvas = self.screen.canvas();
            #[expect(clippy::cast_possible_truncation, reason = "a scale is a small number")]
            {
                info.device_scale_factor = canvas.scale as f32;
            }
            info.rect = seen(canvas);
            info.available_rect = seen(canvas);
            info.depth = 24;
            info.depth_per_component = 8;
            1
        }

        fn screen_point(
            &self,
            _browser: Option<&mut Browser>,
            view_x: c_int,
            view_y: c_int,
            screen_x: Option<&mut c_int>,
            screen_y: Option<&mut c_int>,
        ) -> c_int {
            // The page does not learn where on the screen it is.
            if let (Some(x), Some(y)) = (screen_x, screen_y) {
                (*x, *y) = (view_x, view_y);
            }
            1
        }

        fn on_popup_show(&self, _browser: Option<&mut Browser>, show: c_int) {
            if show == 0 {
                self.screen.state.lock().sheet.set_popup(None);
                pages::paint_again(self.screen.id);
            }
        }

        fn on_popup_size(&self, _browser: Option<&mut Browser>, rect: Option<&Rect>) {
            if let Some(rect) = rect {
                let scale = self.screen.canvas().scale;
                #[expect(clippy::cast_possible_truncation, reason = "screens are small")]
                let pixels = |own: c_int| (f64::from(own) * scale).round() as i32;
                let spot = Spot { x: pixels(rect.x), y: pixels(rect.y) };
                self.screen.state.lock().sheet.set_popup(Some(spot));
                pages::paint_again(self.screen.id);
            }
        }

        fn on_paint(
            &self,
            _browser: Option<&mut Browser>,
            type_: PaintElementType,
            _dirty_rects: Option<&[Rect]>,
            buffer: *const u8,
            width: c_int,
            height: c_int,
        ) {
            if let Some((size, pixels)) = pixels(buffer, width, height) {
                self.screen.paint(type_, size, Painted::Memory(pixels));
            }
        }

        fn on_accelerated_paint(
            &self,
            _browser: Option<&mut Browser>,
            type_: PaintElementType,
            _dirty_rects: Option<&[Rect]>,
            info: Option<&AcceleratedPaintInfo>,
        ) {
            #[cfg(windows)]
            if let Some(info) = info
                && let Some((size, texture)) = texture(info)
                && !self.screen.paint(type_, size, Painted::Card(texture))
            {
                // Another card, or none that can share. The page starts over without it.
                crate::link::post(pages::do_without_card);
            }
            // It is asked for only on Windows, see `pages`.
            #[cfg(not(windows))]
            let _ = (type_, info);
        }
    }
}

#[expect(unsafe_code, reason = "CEF gives the picture as a pointer")]
fn pixels<'a>(buffer: *const u8, width: c_int, height: c_int) -> Option<(Size, &'a [u8])> {
    let size = Size::new(u32::try_from(width).ok()?, u32::try_from(height).ok()?);
    if buffer.is_null() || size.is_empty() {
        return None;
    }
    let length = size.width as usize * size.height as usize * BYTES;
    // SAFETY: CEF has four bytes for each pixel there, until the call it is from returns. The
    // caller uses them only until then.
    let pixels = unsafe { std::slice::from_raw_parts(buffer, length) };
    Some((size, pixels))
}

#[cfg(windows)]
#[expect(unsafe_code, reason = "only CEF knows what the handle is")]
fn texture(info: &AcceleratedPaintInfo) -> Option<(Size, veyvox_video::CardTexture)> {
    let size = &info.extra.coded_size;
    let size = Size::new(
        u32::try_from(size.width).ok()?,
        u32::try_from(size.height).ok()?,
    );
    // SAFETY: the handle is one of this process for a shared texture, and CEF keeps it open
    // until the call it is from returns. Nothing uses it later.
    let texture = unsafe { veyvox_video::CardTexture::new(info.shared_texture_handle.cast()) };
    Some((size, texture))
}

wrap_display_handler! {
    pub(crate) struct Display {
        screen: Arc<Screen>,
    }

    impl DisplayHandler {
        fn on_fullscreen_mode_change(&self, _browser: Option<&mut Browser>, fullscreen: c_int) {
            let news = PageNews::FullScreen(self.screen.id, fullscreen == 1);
            self.screen.news.tell(news);
        }

        fn on_cursor_change(
            &self,
            _browser: Option<&mut Browser>,
            _cursor: CursorHandle,
            type_: CursorType,
            _custom_cursor_info: Option<&CursorInfo>,
        ) -> c_int {
            let cursor = cursor(type_);
            let mut state = self.screen.state.lock();
            if state.cursor != cursor {
                state.cursor = cursor;
                self.screen.news.tell(PageNews::Cursor(self.screen.id, cursor));
            }
            1
        }

        fn on_console_message(
            &self,
            _browser: Option<&mut Browser>,
            _level: LogSeverity,
            message: Option<&CefString>,
            _source: Option<&CefString>,
            line: c_int,
        ) -> c_int {
            // For who makes games: `RUST_LOG=veyvox_embed_engine=debug`.
            tracing::debug!(line, "{}", crate::text::seen(message));
            1
        }
    }
}

/// How the mouse looks. One that a page painted itself is an arrow.
fn cursor(kind: CursorType) -> Cursor {
    const NAMES: [(CursorType, Cursor); 37] = [
        (CursorType::CROSS, Cursor::Crosshair),
        (CursorType::HAND, Cursor::Pointer),
        (CursorType::IBEAM, Cursor::Text),
        (CursorType::WAIT, Cursor::Wait),
        (CursorType::HELP, Cursor::Help),
        (CursorType::EASTRESIZE, Cursor::EwResize),
        (CursorType::WESTRESIZE, Cursor::EwResize),
        (CursorType::EASTWESTRESIZE, Cursor::EwResize),
        (CursorType::NORTHRESIZE, Cursor::NsResize),
        (CursorType::SOUTHRESIZE, Cursor::NsResize),
        (CursorType::NORTHSOUTHRESIZE, Cursor::NsResize),
        (CursorType::NORTHEASTRESIZE, Cursor::NeswResize),
        (CursorType::SOUTHWESTRESIZE, Cursor::NeswResize),
        (CursorType::NORTHEASTSOUTHWESTRESIZE, Cursor::NeswResize),
        (CursorType::NORTHWESTRESIZE, Cursor::NwseResize),
        (CursorType::SOUTHEASTRESIZE, Cursor::NwseResize),
        (CursorType::NORTHWESTSOUTHEASTRESIZE, Cursor::NwseResize),
        (CursorType::COLUMNRESIZE, Cursor::ColResize),
        (CursorType::ROWRESIZE, Cursor::RowResize),
        (CursorType::MOVE, Cursor::Move),
        (CursorType::VERTICALTEXT, Cursor::VerticalText),
        (CursorType::CELL, Cursor::Cell),
        (CursorType::CONTEXTMENU, Cursor::ContextMenu),
        (CursorType::ALIAS, Cursor::Alias),
        (CursorType::PROGRESS, Cursor::Progress),
        (CursorType::NODROP, Cursor::NoDrop),
        (CursorType::COPY, Cursor::Copy),
        (CursorType::NONE, Cursor::None),
        (CursorType::NOTALLOWED, Cursor::NotAllowed),
        (CursorType::ZOOMIN, Cursor::ZoomIn),
        (CursorType::ZOOMOUT, Cursor::ZoomOut),
        (CursorType::GRAB, Cursor::Grab),
        (CursorType::GRABBING, Cursor::Grabbing),
        (CursorType::DND_NONE, Cursor::NoDrop),
        (CursorType::DND_MOVE, Cursor::Move),
        (CursorType::DND_COPY, Cursor::Copy),
        (CursorType::DND_LINK, Cursor::Alias),
    ];
    NAMES
        .into_iter()
        .find(|(it, _)| *it == kind)
        .map_or(Cursor::Default, |(_, cursor)| cursor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_as_large_as_its_place_on_the_screen() {
        let canvas = PageCanvas {
            width: 1920,
            height: 1081,
            scale: 1.5,
            rate: 60,
            screen: None,
            in_memory: false,
        };
        let rect = seen(canvas);
        assert_eq!((rect.width, rect.height), (1280, 721));
        let nothing = PageCanvas { width: 0, ..canvas };
        assert_eq!(seen(nothing).width, 1);
    }

    #[test]
    fn a_mouse_looks_as_the_page_wants() {
        assert_eq!(cursor(CursorType::HAND), Cursor::Pointer);
        assert_eq!(cursor(CursorType::CUSTOM), Cursor::Default);
    }
}
