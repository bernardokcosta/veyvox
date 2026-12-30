//! Files that somebody chooses, drops or saves.

use dioxus::prelude::DragData;
use tokio::sync::oneshot;
use veyvox_client::files::{Content, Outbound, Place};
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{
    Blob, BlobPropertyBag, DataTransferItem, Document, DragEvent, Event, File, FileList,
    FileSystemFileHandle, HtmlInputElement, Window,
    js_sys::{Array, Function, Object, Promise, Reflect, Uint8Array},
};

use super::{Listener, begin, done};

/// A file for a message, as somebody chose it.
pub(super) fn outbound(file: File) -> Outbound {
    Outbound {
        name: file.name(),
        size: size(&file),
        content: Content::File(Place::of(file)),
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "browsers count bytes in numbers with a point"
)]
pub(super) fn size(file: &Blob) -> u64 {
    file.size() as u64
}

pub(super) fn all(files: &FileList) -> Vec<File> {
    (0..files.length()).filter_map(|at| files.get(at)).collect()
}

/// Lets somebody choose files of these kinds.
pub(super) async fn choose(
    document: Document,
    kinds: &'static str,
    may_be_many: bool,
) -> Vec<Outbound> {
    let files = asked(&document, kinds, may_be_many).await;
    files
        .unwrap_or_default()
        .into_iter()
        .map(outbound)
        .collect()
}

async fn asked(document: &Document, kinds: &str, may_be_many: bool) -> Result<Vec<File>, JsValue> {
    let field: HtmlInputElement = document.create_element("input")?.unchecked_into();
    field.set_type("file");
    field.set_accept(kinds);
    field.set_multiple(may_be_many);
    // Safari only says what was chosen for a field that is on the page.
    field.style().set_property("display", "none")?;
    document.body().ok_or(JsValue::NULL)?.append_child(&field)?;

    let (tell, chosen) = oneshot::channel();
    let tell = std::rc::Rc::new(std::cell::Cell::new(Some(tell)));
    let answer = move |_: Event| {
        if let Some(tell) = tell.take() {
            let _ = tell.send(());
        }
    };
    let listeners = [
        Listener::new(&field, "change", answer.clone())?,
        Listener::new(&field, "cancel", answer)?,
    ];
    field.click();
    let _ = chosen.await;
    drop(listeners);
    field.remove();
    Ok(field.files().map_or_else(Vec::new, |files| all(&files)))
}

pub(super) async fn read(file: Outbound) -> Option<Vec<u8>> {
    match file.content {
        Content::File(place) => {
            let file = place.file().await.ok()?;
            bytes(&file).await.ok()
        }
        Content::Bytes(bytes) => Some(bytes.to_vec()),
    }
}

pub(super) async fn bytes(file: &Blob) -> Result<Vec<u8>, JsValue> {
    let all = done(file.array_buffer()).await?;
    Ok(Uint8Array::new(&all).to_vec())
}

/// The bytes as something that the browser reads.
pub(super) async fn blob(file: &Outbound) -> Option<Blob> {
    match &file.content {
        Content::File(place) => place.file().await.ok().map(File::into),
        Content::Bytes(bytes) => blob_of(bytes, "").ok(),
    }
}

pub(super) fn blob_of(bytes: &[u8], kind: &str) -> Result<Blob, JsValue> {
    let about = BlobPropertyBag::new();
    about.set_type(kind);
    let parts = Array::of1(&Uint8Array::from(bytes));
    Blob::new_with_u8_array_sequence_and_options(&parts, &about)
}

pub(super) fn forget(file: &Outbound) {
    if let Content::File(place) = &file.content {
        let place = place.clone();
        begin(async move { place.forget().await });
    }
}

/// Lets somebody choose where to save a file. A browser that cannot saves it where it saves
/// everything.
pub(super) async fn choose_place(window: Window, name: String) -> Option<Place> {
    let place = Place::download(name.clone());
    let ask = Reflect::get(&window, &"showSaveFilePicker".into()).ok()?;
    let Ok(ask) = ask.dyn_into::<Function>() else {
        return Some(place);
    };
    let wish = Object::new();
    Reflect::set(&wish, &"suggestedName".into(), &name.into()).ok()?;
    let chosen: Promise = ask.call1(&window, &wish).ok()?.dyn_into().ok()?;
    // Whoever closes the window wants no file.
    let handle: FileSystemFileHandle = done(chosen).await.ok()?.dyn_into().ok()?;
    Some(place.with(handle).await)
}

/// What somebody let go of over the page. Folders are left out.
pub(super) fn dropped(event: &DragData) -> Vec<Outbound> {
    let Some(data) = event
        .downcast::<DragEvent>()
        .and_then(DragEvent::data_transfer)
    else {
        return Vec::new();
    };
    let items = data.items();
    (0..items.length())
        .filter_map(|at| items.get(at))
        .filter(|item| item.kind() == "file")
        .filter_map(|item| dropped_one(&item))
        .collect()
}

fn dropped_one(item: &DataTransferItem) -> Option<Outbound> {
    if item
        .webkit_get_as_entry()
        .ok()?
        .is_some_and(|it| it.is_directory())
    {
        return None;
    }
    let file = item.get_as_file().ok()??;
    let mut file = outbound(file);
    // The question has to be asked now: the browser forgets the files right after this.
    if let Some(handle) = asked_handle(item)
        && let Content::File(place) = &mut file.content
    {
        *place = place
            .clone()
            .with_later(async move { done(handle).await.ok()?.dyn_into().ok() });
    }
    Some(file)
}

fn asked_handle(item: &DataTransferItem) -> Option<Promise> {
    let ask = Reflect::get(item, &"getAsFileSystemHandle".into()).ok()?;
    let ask: Function = ask.dyn_into().ok()?;
    ask.call0(item).ok()?.dyn_into().ok()
}
