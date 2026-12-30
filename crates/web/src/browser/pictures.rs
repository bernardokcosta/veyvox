//! Pictures that somebody chose, looked at and drawn again by the browser.

use veyvox_client::files::Outbound;
use veyvox_ui::{Area, Percent, Prepared, Shown};
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{
    Blob, CanvasRenderingContext2d, File, FilePropertyBag, HtmlCanvasElement, ImageBitmap, Url,
    js_sys::{Array, Reflect},
};

use super::{done, files, lighter};
use crate::pictures::{HEAVY, KINDS, Kind, QUALITY, SIDE, WORTH_IT, fitted, moves, renamed};

/// A picture as small as the message field shows it, for sharp screens.
const PREVIEW: u32 = 300;
/// How much of a file says whether its picture moves.
const HEAD: i32 = 64 * 1024;
const WEBP: &str = "image/webp";

/// A picture that is unpacked. It takes a lot of memory until this is dropped.
struct Open(ImageBitmap);

impl Open {
    /// Upright, however the camera was held.
    async fn read(file: &Blob) -> Result<Self, JsValue> {
        let window = web_sys::window().ok_or(JsValue::NULL)?;
        let picture = done(window.create_image_bitmap_with_blob(file)?).await?;
        Ok(Self(picture.dyn_into()?))
    }

    fn size(&self) -> (u32, u32) {
        (self.0.width(), self.0.height())
    }

    /// Draws a part of it in this size.
    async fn drawn(
        &self,
        part: Area,
        (width, height): (u32, u32),
        kind: &str,
    ) -> Result<Blob, JsValue> {
        let document = web_sys::window().and_then(|window| window.document());
        let canvas = document.ok_or(JsValue::NULL)?.create_element("canvas")?;
        let canvas: HtmlCanvasElement = canvas.dyn_into()?;
        canvas.set_width(width);
        canvas.set_height(height);
        let brush = canvas.get_context("2d")?.ok_or(JsValue::NULL)?;
        let brush: CanvasRenderingContext2d = brush.dyn_into()?;
        let (across, down) = (f64::from(width), f64::from(height));
        if kind == "image/jpeg" {
            // It has nothing transparent, which would be black.
            brush.set_fill_style_str("#ffffff");
            brush.fill_rect(0.0, 0.0, across, down);
        }
        Reflect::set(&brush, &"imageSmoothingQuality".into(), &"high".into())?;
        brush.draw_image_with_image_bitmap_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(
            &self.0,
            part.x.into(),
            part.y.into(),
            part.width.into(),
            part.height.into(),
            0.0,
            0.0,
            across,
            down,
        )?;
        encoded(&canvas, kind).await
    }

    /// All of it, with no side longer than `side`.
    async fn fitted(&self, side: u32, kind: &str) -> Result<Blob, JsValue> {
        let (width, height) = self.size();
        let all = Area {
            x: 0,
            y: 0,
            width,
            height,
        };
        self.drawn(all, fitted((width, height), side), kind).await
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.0.close();
    }
}

async fn encoded(canvas: &HtmlCanvasElement, kind: &str) -> Result<Blob, JsValue> {
    let (tell, told) = tokio::sync::oneshot::channel();
    let hear = wasm_bindgen::closure::Closure::once(move |file: Option<Blob>| {
        let _ = tell.send(file);
    });
    canvas.to_blob_with_type_and_encoder_options(
        hear.as_ref().unchecked_ref(),
        kind,
        &QUALITY.into(),
    )?;
    let file = told.await.ok().flatten();
    file.ok_or_else(|| "the browser did not draw it".into())
}

pub(super) async fn open(file: Outbound) -> Option<Shown> {
    let file = files::blob(&file).await?;
    let (width, height) = Open::read(&file).await.ok()?.size();
    Some(Shown {
        address: Url::create_object_url_with_blob(&file).ok()?,
        width,
        height,
    })
}

pub(super) async fn cut(file: Outbound, area: Area, most: Option<u32>) -> Option<Vec<u8>> {
    let file = files::blob(&file).await?;
    let picture = Open::read(&file).await.ok()?;
    let size = (area.width, area.height);
    let size = most.map_or(size, |most| fitted(size, most));
    let part = picture.drawn(area, size, WEBP).await.ok()?;
    files::bytes(&part).await.ok()
}

pub(super) async fn prepare(
    mut file: Outbound,
    may_shrink: bool,
    percent: Percent,
) -> Option<Prepared> {
    let source = files::blob(&file).await?;
    if !source.type_().starts_with("image/") {
        if may_shrink && let Some(film) = lighter::film(&file.name, &source, &percent).await {
            file = files::outbound(film);
        }
        return Some(Prepared {
            file,
            preview: None,
        });
    }
    let Ok(picture) = Open::read(&source).await else {
        // The browser cannot show it, but it can still be sent.
        return Some(Prepared {
            file,
            preview: None,
        });
    };
    if may_shrink && let Some(photo) = lighter(&file.name, &source, &picture).await {
        file = files::outbound(photo);
    }
    let preview = picture.fitted(PREVIEW, WEBP).await.ok();
    let preview = preview.and_then(|it| Url::create_object_url_with_blob(&it).ok());
    Some(Prepared { file, preview })
}

/// A photo drawn again, if that makes it much lighter. Where it was taken and other notes of
/// the camera do not stay.
async fn lighter(name: &str, source: &Blob, picture: &Open) -> Option<File> {
    let kind = KINDS.iter().find(|kind| kind.is(&source.type_()))?;
    if source.size() < HEAVY || does_move(kind, source).await? {
        return None;
    }
    let drawn = picture.fitted(SIDE, kind.becomes).await.ok()?;
    // A browser that cannot write such a file writes another one.
    if drawn.type_() != kind.becomes || drawn.size() > source.size() * WORTH_IT {
        return None;
    }
    let about = FilePropertyBag::new();
    about.set_type(kind.becomes);
    let name = renamed(name, kind.extension);
    File::new_with_blob_sequence_and_options(&Array::of1(&drawn), &name, &about).ok()
}

async fn does_move(kind: &Kind, source: &Blob) -> Option<bool> {
    let head = source.slice_with_i32_and_i32(0, HEAD).ok()?;
    Some(moves(kind, &files::bytes(&head).await.ok()?))
}

/// The same picture as a file of another kind.
pub(super) async fn converted(file: &Blob, kind: &str) -> Result<Blob, JsValue> {
    Open::read(file).await?.fitted(u32::MAX, kind).await
}
