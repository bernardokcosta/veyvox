//! Files that somebody chose in a browser.

use std::{io, pin::pin};

use bytes::Bytes;
use futures_util::StreamExt as _;
use reqwest::{Response, StatusCode, header::RANGE};
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc::unbounded_channel, oneshot};
use url::Url;
use wasm_bindgen::{JsCast as _, JsValue, closure::Closure};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    Blob, File, FileSystemCreateWritableOptions, FileSystemFileHandle,
    FileSystemWritableFileStream, HtmlAnchorElement, ProgressEvent, XmlHttpRequest,
    js_sys::{Array, Uint8Array},
};

use super::{
    Arrived, LAST_ANSWER, NotMoved, PART_TYPE, SILENCE, Step, TUS, TUS_VERSION, Upload, broken,
    handles, starts_at,
};
use crate::{
    api::{Api, Failure, PATIENCE},
    tasks,
    time::timeout,
};

/// Where a file is. It is the one somebody chose, or one that will be there. When the page is
/// loaded again, only those are still known that the browser keeps a handle for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    name: String,
    handle: Option<String>,
    #[serde(skip)]
    file: Option<File>,
}

impl Place {
    /// A file that somebody chose.
    #[must_use]
    pub fn of(file: File) -> Self {
        Self {
            name: file.name(),
            handle: None,
            file: Some(file),
        }
    }

    /// Where the browser saves files by itself.
    #[must_use]
    pub const fn download(name: String) -> Self {
        Self {
            name,
            handle: None,
            file: None,
        }
    }

    /// The same, with a handle for the next time.
    #[must_use]
    pub async fn with(mut self, handle: FileSystemFileHandle) -> Self {
        self.name = handle.name();
        keep(self.new_handle(), handle).await;
        self
    }

    /// The same for a handle that the browser is still looking for.
    #[must_use]
    pub fn with_later(
        mut self,
        handle: impl Future<Output = Option<FileSystemFileHandle>> + 'static,
    ) -> Self {
        let key = self.new_handle();
        tasks::begin(async move {
            if let Some(handle) = handle.await {
                keep(key, handle).await;
            }
        });
        self
    }

    fn new_handle(&mut self) -> String {
        let key = format!("{:032x}", rand::random::<u128>());
        self.handle.insert(key).clone()
    }

    /// What it is called.
    #[must_use]
    pub fn name(&self) -> Option<String> {
        Some(self.name.clone())
    }

    /// The file, if the page may read it.
    ///
    /// # Errors
    ///
    /// Fails if it is not known any more, or somebody does not let the page.
    pub async fn file(&self) -> io::Result<File> {
        match (&self.file, &self.handle) {
            (Some(file), _) => Ok(file.clone()),
            (None, Some(handle)) => handles::file(handle).await,
            (None, None) => Err(io::ErrorKind::NotFound.into()),
        }
    }

    /// It is not needed any more.
    pub async fn forget(&self) {
        if let Some(handle) = &self.handle
            && let Err(error) = handles::forget(handle).await
        {
            tracing::debug!(%error, "a file is still known");
        }
    }
}

async fn keep(key: String, handle: FileSystemFileHandle) {
    if let Err(error) = handles::keep(&key, &handle).await {
        tracing::info!(%error, "a file is not known the next time");
    }
}

/// Where the bytes of a file are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    /// The browser has it and reads it when it is needed.
    File(Place),
    /// Only here, such as a picture that was pasted.
    Bytes(Bytes),
}

impl Content {
    /// How many bytes it has now.
    pub(super) async fn length(&self) -> io::Result<u64> {
        match self {
            Self::File(place) => Ok(bytes(place.file().await?.size())),
            Self::Bytes(all) => Ok(all.len() as u64),
        }
    }

    /// A stretch of it, as a browser sends it.
    async fn stretch(&self, from: u64, to: u64) -> io::Result<Blob> {
        match self {
            Self::File(place) => {
                let part = place
                    .file()
                    .await?
                    .slice_with_f64_and_f64(count(from), count(to));
                part.map_err(|error| broken(&error))
            }
            Self::Bytes(bytes) => {
                let range = place(from)?..place(to)?;
                let part = bytes
                    .get(range)
                    .ok_or_else(|| io::Error::from(io::ErrorKind::UnexpectedEof))?;
                let parts = Array::of1(&Uint8Array::from(part));
                Blob::new_with_u8_array_sequence(&parts).map_err(|error| broken(&error))
            }
        }
    }
}

fn place(at: u64) -> io::Result<usize> {
    usize::try_from(at).map_err(io::Error::other)
}

/// A request that says how far it is, which `fetch` does not. It ends when this is dropped.
struct Sending(XmlHttpRequest);

impl Drop for Sending {
    fn drop(&mut self) {
        self.0.set_onloadend(None);
        if let Ok(upload) = self.0.upload() {
            upload.set_onprogress(None);
        }
        let _ = self.0.abort();
    }
}

impl Upload<'_> {
    /// Sends a part of it.
    pub(super) async fn send(
        &self,
        path: &str,
        from: u64,
        to: u64,
        say: &mut impl FnMut(Step),
    ) -> Result<Arrived, NotMoved> {
        let part = self.file.content.stretch(from, to).await?;
        let request = XmlHttpRequest::new().map_err(|error| broken(&error))?;
        let (tell, mut moved) = unbounded_channel();
        let progress = Closure::<dyn FnMut(ProgressEvent)>::new(move |event: ProgressEvent| {
            let _ = tell.send(bytes(event.loaded()));
        });
        let (over, mut ended) = oneshot::channel();
        let end = Closure::once(move || {
            let _ = over.send(());
        });
        self.prepare(&request, path, from)
            .map_err(|error| broken(&error))?;
        let upload = request.upload().map_err(|error| broken(&error))?;
        upload.set_onprogress(Some(progress.as_ref().unchecked_ref()));
        request.set_onloadend(Some(end.as_ref().unchecked_ref()));
        let request = Sending(request);
        request
            .0
            .send_with_opt_blob(Some(&part))
            .map_err(|error| broken(&error))?;

        let mut offset = from;
        loop {
            let patience = if offset >= self.file.size {
                LAST_ANSWER
            } else {
                SILENCE
            };
            tokio::select! {
                biased;
                _ = &mut ended => break,
                step = timeout(patience, moved.recv()) => {
                    let step = step.map_err(|_| Failure::Unreachable)?;
                    let there = from + step.unwrap_or_default();
                    // The last progress comes with the end, and then nothing for a while.
                    offset = there.clamp(offset, to);
                    say(Step::Moved(offset));
                }
            }
        }
        Ok(read(&request.0)?)
    }

    fn prepare(&self, request: &XmlHttpRequest, path: &str, from: u64) -> Result<(), JsValue> {
        let address = self.api.origin().at(&format!("/api{path}"));
        request.open_with_async("PATCH", address.as_str(), true)?;
        if let Some(token) = self.api.token() {
            request.set_request_header("Authorization", &format!("Bearer {}", token.reveal()))?;
        }
        request.set_request_header(TUS, TUS_VERSION)?;
        request.set_request_header("Upload-Offset", &from.to_string())?;
        request.set_request_header("Content-Type", PART_TYPE)
    }
}

fn read(request: &XmlHttpRequest) -> Result<Arrived, Failure> {
    let status = request.status().unwrap_or_default();
    let text = request.response_text().ok().flatten().unwrap_or_default();
    let number = |name: &str| {
        let value = request.get_response_header(name).ok().flatten()?;
        value.trim().parse::<u64>().ok()
    };
    match status {
        0 => Err(Failure::Unreachable),
        200..300 => Arrived::read(status, number("Upload-Offset"), text.as_bytes()),
        _ => Err(Failure::refused(
            status,
            number("Retry-After"),
            text.as_bytes(),
        )),
    }
}

/// Saves what is at an address where somebody chose. With `goes_on` it begins where the last
/// attempt ended, if the browser can do that.
///
/// `say` hears how many bytes are there, and how many there will be if that is known.
///
/// # Errors
///
/// [`NotMoved::Asked`] if it cannot be had, [`NotMoved::Here`] if it cannot be written.
pub async fn download(
    http: &reqwest::Client,
    from: Url,
    to: &Place,
    goes_on: bool,
    say: impl FnMut(u64, Option<u64>),
) -> Result<(), NotMoved> {
    match &to.handle {
        Some(handle) => {
            let handle = handles::writable(handle).await?;
            write(http, from, &handle, goes_on, say).await?;
            to.forget().await;
        }
        None => collect(http, from, &to.name, say).await?,
    }
    Ok(())
}

/// Removes what is there of a file that does not come after all.
pub async fn forget_download(to: &Place) {
    to.forget().await;
}

async fn asked(request: reqwest::RequestBuilder) -> Result<Response, Failure> {
    timeout(PATIENCE, Api::answered(request))
        .await
        .map_err(|_| Failure::Unreachable)?
}

/// Writes it into a file on the disk. The browser puts it there when it is closed.
async fn write(
    http: &reqwest::Client,
    from: Url,
    to: &FileSystemFileHandle,
    goes_on: bool,
    mut say: impl FnMut(u64, Option<u64>),
) -> Result<(), NotMoved> {
    let mut has = 0;
    if goes_on {
        let file: File = JsFuture::from(to.get_file())
            .await
            .map_err(|error| broken(&error))?
            .unchecked_into();
        has = bytes(file.size());
    }
    let mut request = http.get(from.clone());
    if has > 0 {
        request = request.header(RANGE, format!("bytes={has}-"));
    }
    let answer = match asked(request).await {
        Err(Failure::Refused(refusal)) if refusal.status == 416 => {
            // There is not that much of it. It is another file now.
            has = 0;
            asked(http.get(from)).await?
        }
        answer => answer?,
    };
    if !(answer.status() == StatusCode::PARTIAL_CONTENT && starts_at(&answer, has)) {
        has = 0;
    }

    let options = FileSystemCreateWritableOptions::new();
    options.set_keep_existing_data(has > 0);
    let sink: FileSystemWritableFileStream =
        JsFuture::from(to.create_writable_with_options(&options))
            .await
            .map_err(|error| broken(&error))?
            .unchecked_into();
    let sink = Sink(sink);
    if has > 0 {
        let seek = sink.0.seek_with_f64(count(has));
        let seek = seek.map_err(|error| broken(&error))?;
        JsFuture::from(seek).await.map_err(|error| broken(&error))?;
    }

    let total = answer.content_length().map(|rest| has + rest);
    let mut pieces = pin!(answer.bytes_stream());
    say(has, total);
    while let Some(piece) = timeout(SILENCE, pieces.next())
        .await
        .map_err(|_| Failure::Unreachable)?
    {
        let piece = piece.map_err(|_| Failure::Unreachable)?;
        let written = sink.0.write_with_buffer_source(&Uint8Array::from(&*piece));
        let written = written.map_err(|error| broken(&error))?;
        JsFuture::from(written)
            .await
            .map_err(|error| broken(&error))?;
        has += piece.len() as u64;
        say(has, total);
    }
    sink.finish().await?;
    Ok(())
}

/// A file that is being written. What did arrive is there for the next attempt, also if this
/// is dropped early.
struct Sink(FileSystemWritableFileStream);

impl Sink {
    async fn finish(self) -> io::Result<()> {
        let closed = JsFuture::from(self.0.close()).await;
        closed.map(drop).map_err(|error| broken(&error))
    }
}

impl Drop for Sink {
    fn drop(&mut self) {
        let closed = self.0.close();
        tasks::begin(async move {
            // It is an error if it was closed before.
            let _ = JsFuture::from(closed).await;
        });
    }
}

/// Reads all of it and lets the browser save it where it saves everything.
async fn collect(
    http: &reqwest::Client,
    from: Url,
    name: &str,
    mut say: impl FnMut(u64, Option<u64>),
) -> Result<(), NotMoved> {
    let answer = asked(http.get(from)).await?;
    let total = answer.content_length();
    let mut pieces = pin!(answer.bytes_stream());
    let parts = Array::new();
    let mut has = 0;
    while let Some(piece) = timeout(SILENCE, pieces.next())
        .await
        .map_err(|_| Failure::Unreachable)?
    {
        let piece = piece.map_err(|_| Failure::Unreachable)?;
        parts.push(&Uint8Array::from(&*piece));
        has += piece.len() as u64;
        say(has, total);
    }
    save(&parts, name).map_err(|error| broken(&error))?;
    Ok(())
}

fn save(parts: &Array, name: &str) -> Result<(), JsValue> {
    let blob = Blob::new_with_u8_array_sequence(parts)?;
    let address = web_sys::Url::create_object_url_with_blob(&blob)?;
    let page = web_sys::window().and_then(|window| window.document());
    let link = page.ok_or(JsValue::NULL)?.create_element("a")?;
    let link: HtmlAnchorElement = link.unchecked_into();
    link.set_href(&address);
    link.set_download(name);
    link.click();
    web_sys::Url::revoke_object_url(&address)
}

#[expect(
    clippy::cast_precision_loss,
    reason = "browsers count bytes in numbers with a point"
)]
const fn count(bytes: u64) -> f64 {
    bytes as f64
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "browsers count bytes in numbers with a point"
)]
const fn bytes(count: f64) -> u64 {
    count as u64
}
