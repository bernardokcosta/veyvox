//! Copying and pasting.

use std::{cell::Cell, rc::Rc};

use tokio::sync::oneshot;
use veyvox_client::{files::Outbound, time::timeout};
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{
    Blob, ClipboardEvent, ClipboardItem, Document, HtmlDocument, HtmlTextAreaElement, Response,
    js_sys::{Array, Object, Reflect},
};

use super::{Listener, SOON, begin, done, files, pictures};

/// Copies a text. Without `https` a browser has only the old way.
pub(super) fn copy(document: &Document, text: String) {
    let clipboard = web_sys::window()
        .filter(web_sys::Window::is_secure_context)
        .map(|window| window.navigator().clipboard());
    let document = document.clone();
    begin(async move {
        let is_done = match clipboard {
            Some(clipboard) => done(clipboard.write_text(&text)).await.is_ok(),
            None => false,
        };
        if !is_done && let Err(error) = copy_with_a_field(&document, &text) {
            tracing::warn!(?error, "nothing was copied");
        }
    });
}

fn copy_with_a_field(document: &Document, text: &str) -> Result<(), JsValue> {
    let before = document.active_element();
    let field: HtmlTextAreaElement = document.create_element("textarea")?.unchecked_into();
    field.set_value(text);
    field.style().set_property("position", "fixed")?;
    field.style().set_property("opacity", "0")?;
    document.body().ok_or(JsValue::NULL)?.append_child(&field)?;
    field.select();
    let done = document
        .unchecked_ref::<HtmlDocument>()
        .exec_command("copy");
    field.remove();
    if let Some(before) = before.and_then(|it| it.dyn_into::<web_sys::HtmlElement>().ok()) {
        let _ = before.focus();
    }
    done.map(drop)
}

/// Copies the picture at an address, as a PNG: nothing else can be copied everywhere.
pub(super) async fn copy_picture(address: String) -> bool {
    let copied = async {
        let window = web_sys::window().ok_or(JsValue::NULL)?;
        let picture = async move { png(&address).await };
        let picture = wasm_bindgen_futures::future_to_promise(picture);
        let item = Object::new();
        Reflect::set(&item, &"image/png".into(), &picture)?;
        // It is asked at once and filled later: some browsers only allow it right after
        // somebody pressed something.
        let item = ClipboardItem::new_with_record_from_str_to_blob_promise(&item)?;
        done(window.navigator().clipboard().write(&Array::of1(&item))).await
    };
    let copied: Result<JsValue, JsValue> = copied.await;
    copied.is_ok()
}

async fn png(address: &str) -> Result<JsValue, JsValue> {
    let window = web_sys::window().ok_or(JsValue::NULL)?;
    let answer: Response = done(window.fetch_with_str(address)).await?.dyn_into()?;
    if !answer.ok() {
        return Err(JsValue::NULL);
    }
    let file: Blob = done(answer.blob()?).await?.dyn_into()?;
    if file.type_() == "image/png" {
        return Ok(file.into());
    }
    pictures::converted(&file, "image/png")
        .await
        .map(Into::into)
}

/// The files that are pasted by the keys which are being pressed. The browser says them
/// right after.
pub(super) async fn copied(document: Document) -> Vec<Outbound> {
    let (tell, told) = oneshot::channel();
    let tell = Cell::new(Some(tell));
    let hear = move |event: ClipboardEvent| {
        let files = event
            .clipboard_data()
            .and_then(|data| data.files())
            .map_or_else(Vec::new, |files| files::all(&files));
        if !files.is_empty() {
            // Else a field would get the name of the file.
            event.prevent_default();
        }
        if let Some(tell) = tell.take() {
            let _ = tell.send(files);
        }
    };
    let Ok(_listener) = Listener::new(&document, "paste", hear).map(Rc::new) else {
        return Vec::new();
    };
    let files = timeout(SOON, told).await;
    let files = files.ok().and_then(Result::ok).unwrap_or_default();
    files.into_iter().map(files::outbound).collect()
}
