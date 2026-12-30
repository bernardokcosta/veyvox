//! Files on the disk that somebody let the page use. The browser keeps a handle for each, so
//! that a transfer goes on after the page was loaded again. Only some browsers have them.

use std::{cell::RefCell, io, rc::Rc};

use tokio::sync::oneshot;
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    Event, File, FileSystemFileHandle, IdbDatabase, IdbObjectStore, IdbOpenDbRequest, IdbRequest,
    IdbTransactionMode,
    js_sys::{Function, Object, Promise, Reflect},
};

use super::broken;

const DATABASE: &str = "veyvox-files";
const STORE: &str = "handles";

/// Keeps a handle under a name.
pub(super) async fn keep(key: &str, handle: &FileSystemFileHandle) -> io::Result<()> {
    let store = store(IdbTransactionMode::Readwrite).await?;
    let request = store.put_with_key(handle, &key.into());
    answer(&request.map_err(|error| broken(&error))?).await?;
    Ok(())
}

/// Forgets it. The file stays.
pub(super) async fn forget(key: &str) -> io::Result<()> {
    let store = store(IdbTransactionMode::Readwrite).await?;
    let request = store.delete(&key.into());
    answer(&request.map_err(|error| broken(&error))?).await?;
    Ok(())
}

/// The file behind a name, if the page may still read it.
pub(super) async fn file(key: &str) -> io::Result<File> {
    let handle = allowed(key, "read").await?;
    let file = JsFuture::from(handle.get_file()).await;
    file.map_err(|error| broken(&error))?
        .dyn_into()
        .map_err(|_| io::ErrorKind::NotFound.into())
}

/// What is behind a name, to be written.
pub(super) async fn writable(key: &str) -> io::Result<FileSystemFileHandle> {
    allowed(key, "readwrite").await
}

async fn allowed(key: &str, mode: &str) -> io::Result<FileSystemFileHandle> {
    let store = store(IdbTransactionMode::Readonly).await?;
    let request = store.get(&key.into()).map_err(|error| broken(&error))?;
    let handle: FileSystemFileHandle = answer(&request)
        .await?
        .dyn_into()
        .map_err(|_| io::Error::from(io::ErrorKind::NotFound))?;

    let wish = Object::new();
    Reflect::set(&wish, &"mode".into(), &mode.into()).map_err(|error| broken(&error))?;
    // The second only asks somebody if they just pressed something. Else it is a no.
    for question in ["queryPermission", "requestPermission"] {
        let ask = Reflect::get(&handle, &question.into()).map_err(|error| broken(&error))?;
        let Ok(ask) = ask.dyn_into::<Function>() else {
            return Ok(handle);
        };
        let said = ask.call1(&handle, &wish).map_err(|error| broken(&error))?;
        let said = JsFuture::from(Promise::resolve(&said)).await;
        if said.is_ok_and(|said| said.as_string().as_deref() == Some("granted")) {
            return Ok(handle);
        }
    }
    Err(io::ErrorKind::PermissionDenied.into())
}

async fn store(mode: IdbTransactionMode) -> io::Result<IdbObjectStore> {
    let database = open().await.map_err(|error| broken(&error))?;
    let transaction = database.transaction_with_str_and_mode(STORE, mode);
    transaction
        .and_then(|transaction| transaction.object_store(STORE))
        .map_err(|error| broken(&error))
}

async fn open() -> Result<IdbDatabase, JsValue> {
    let window = web_sys::window().ok_or(JsValue::NULL)?;
    let factory = window.indexed_db()?.ok_or(JsValue::NULL)?;
    let request = factory.open_with_u32(DATABASE, 1)?;
    let fresh = request.clone();
    let make = Closure::once(move |_: Event| {
        let database = fresh.result().ok()?.dyn_into::<IdbDatabase>().ok()?;
        database.create_object_store(STORE).ok()
    });
    request.set_onupgradeneeded(Some(make.as_ref().unchecked_ref()));
    let database = answer(request.unchecked_ref::<IdbRequest>()).await;
    request
        .unchecked_ref::<IdbOpenDbRequest>()
        .set_onupgradeneeded(None);
    database.map_err(|error| error.to_string())?.dyn_into()
}

/// Waits for a request to the database.
async fn answer(request: &IdbRequest) -> io::Result<JsValue> {
    let (tell, told) = oneshot::channel();
    let tell = Rc::new(RefCell::new(Some(tell)));
    let end = Closure::<dyn FnMut()>::new(move || {
        if let Some(tell) = tell.borrow_mut().take() {
            let _ = tell.send(());
        }
    });
    request.set_onsuccess(Some(end.as_ref().unchecked_ref()));
    request.set_onerror(Some(end.as_ref().unchecked_ref()));
    let _ = told.await;
    request.set_onsuccess(None);
    request.set_onerror(None);
    request.result().map_err(|error| broken(&error))
}
