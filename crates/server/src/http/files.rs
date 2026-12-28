//! Files on their way here and back.
//!
//! They come in with the tus protocol, version 1.0, which clients have ready-made
//! parts for: <https://tus.io/protocols/resumable-upload>. Of its extensions there are
//! `creation`, `creation-with-upload`, `expiration` and `termination`.

use std::{fmt::Write as _, io::ErrorKind, path::Path};

use axum::{
    Json, Router,
    body::Body,
    extract::{Path as PathValue, Request, State},
    http::{
        HeaderMap, HeaderName, HeaderValue, Method, StatusCode,
        header::{
            CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_SECURITY_POLICY, CONTENT_TYPE, LOCATION,
            X_CONTENT_TYPE_OPTIONS, X_FRAME_OPTIONS,
        },
    },
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, head, post},
};
use base64::{
    Engine as _,
    alphabet::STANDARD,
    engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig},
};
use tower_http::services::ServeFile;
use veyvox_domain::ids::UserId;
use veyvox_protocol::ErrorCode;
use veyvox_services::{
    Failure,
    uploads::{Announcement, Progress, Received, UploadId},
};

use super::{Failed, caller::signed_in};
use crate::Server;

const TUS_VERSION: HeaderValue = HeaderValue::from_static("1.0.0");
const TUS_RESUMABLE: HeaderName = HeaderName::from_static("tus-resumable");
const TUS_VERSIONS: HeaderName = HeaderName::from_static("tus-version");
const UPLOAD_OFFSET: HeaderName = HeaderName::from_static("upload-offset");
const UPLOAD_LENGTH: HeaderName = HeaderName::from_static("upload-length");
const UPLOAD_METADATA: HeaderName = HeaderName::from_static("upload-metadata");
const UPLOAD_EXPIRES: HeaderName = HeaderName::from_static("upload-expires");
/// The type of a part.
const PART: &str = "application/offset+octet-stream";
/// Nothing in a file may run or load anything, should somebody open it as a page.
const FILE_POLICY: HeaderValue =
    HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'; img-src 'self'");
/// A file never changes under its name.
const FOREVER: HeaderValue = HeaderValue::from_static("public, max-age=31536000, immutable");

/// Clients encode with and without padding.
const METADATA: GeneralPurpose = GeneralPurpose::new(
    &STANDARD,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

pub fn routes() -> Router<Server> {
    let uploads = Router::new()
        .route("/files", post(create))
        .route("/files/", post(create))
        .route("/files/{id}", head(progress).patch(receive).delete(cancel))
        .layer(middleware::from_fn(speak_tus));

    Router::new()
        .merge(uploads)
        .route("/uploads/{name}", get(serve_upload))
}

/// Refuses another version of the protocol, and names ours in every answer.
async fn speak_tus(request: Request, next: Next) -> Response {
    let mut response = if request.headers().get(TUS_RESUMABLE) == Some(&TUS_VERSION) {
        next.run(request).await
    } else {
        (
            StatusCode::PRECONDITION_FAILED,
            [(TUS_VERSIONS, TUS_VERSION)],
        )
            .into_response()
    };
    response.headers_mut().insert(TUS_RESUMABLE, TUS_VERSION);
    response
}

/// `POST /api/files`: announces a file. It can bring the first part along.
async fn create(State(server): State<Server>, request: Request) -> Result<Response, Failed> {
    let (user_id, headers, body) = open(&server, request).await?;
    let metadata = text(&headers, &UPLOAD_METADATA).unwrap_or_default();
    let announcement = Announcement {
        length: number(&headers, &UPLOAD_LENGTH)?,
        name: file_name(metadata).ok_or(ErrorCode::ValidationFailed)?,
        metadata: metadata.to_owned(),
    };
    let is_empty = announcement.length == 0;
    let begun = server.app.begin_upload(user_id, announcement).await?;
    let location = HeaderValue::from_str(&format!("/api/files/{}", begun.id))
        .map_err(|_| ErrorCode::InternalError)?;

    let mut response = if is_empty || is_part(&headers) {
        let received = server
            .app
            .receive_upload(user_id, begun.id, 0, body.into_data_stream())
            .await?;
        answer(&received)
    } else {
        expiry(&begun).into_response()
    };
    *response.status_mut() = StatusCode::CREATED;
    response.headers_mut().insert(LOCATION, location);
    Ok(response)
}

/// `HEAD /api/files/:id`: where to go on.
async fn progress(
    State(server): State<Server>,
    PathValue(id): PathValue<String>,
    request: Request,
) -> Result<Response, Failed> {
    let (user_id, ..) = open(&server, request).await?;
    let progress = server.app.upload_progress(user_id, upload(&id)?).await?;

    let mut response = expiry(&progress).into_response();
    let headers = response.headers_mut();
    headers.insert(UPLOAD_OFFSET, progress.offset.into());
    headers.insert(UPLOAD_LENGTH, progress.length.into());
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if let Ok(metadata) = HeaderValue::from_str(&progress.metadata) {
        headers.insert(UPLOAD_METADATA, metadata);
    }
    Ok(response)
}

/// `PATCH /api/files/:id`: a part. The last one is answered with the file.
async fn receive(
    State(server): State<Server>,
    PathValue(id): PathValue<String>,
    request: Request,
) -> Result<Response, Failed> {
    let (user_id, headers, body) = open(&server, request).await?;
    let offset = number(&headers, &UPLOAD_OFFSET)?;
    if !is_part(&headers) {
        return Err(ErrorCode::ValidationFailed.into());
    }

    let received = server
        .app
        .receive_upload(user_id, upload(&id)?, offset, body.into_data_stream())
        .await?;
    Ok(answer(&received))
}

/// `DELETE /api/files/:id`: gives an upload up.
async fn cancel(
    State(server): State<Server>,
    PathValue(id): PathValue<String>,
    request: Request,
) -> Result<StatusCode, Failed> {
    let (user_id, ..) = open(&server, request).await?;
    server.app.cancel_upload(user_id, upload(&id)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Who asks, and what. Parts of files have limits of their own, so that a large one
/// does not keep somebody from writing messages.
async fn open(server: &Server, request: Request) -> Result<(UserId, HeaderMap, Body), Failed> {
    let (parts, body) = request.into_parts();
    let actor = signed_in(&parts, server).await?;
    Ok((actor.user_id, parts.headers, body))
}

fn answer(received: &Received) -> Response {
    match received {
        Received::Part(progress) => (
            StatusCode::NO_CONTENT,
            [(UPLOAD_OFFSET, HeaderValue::from(progress.offset))],
            expiry(progress),
        )
            .into_response(),
        // What was announced: the file can be smaller now, without its metadata.
        Received::Whole { attachment, length } => (
            [(UPLOAD_OFFSET, HeaderValue::from(*length))],
            Json(attachment),
        )
            .into_response(),
    }
}

fn expiry(progress: &Progress) -> [(HeaderName, HeaderValue); 1] {
    let at = u64::try_from(progress.expires_at).unwrap_or_default();
    let date = std::time::UNIX_EPOCH + std::time::Duration::from_millis(at);
    let date = HeaderValue::from_str(&httpdate::fmt_http_date(date));
    [(
        UPLOAD_EXPIRES,
        date.unwrap_or(HeaderValue::from_static("0")),
    )]
}

fn upload(id: &str) -> Result<UploadId, ErrorCode> {
    id.parse().map_err(|_| ErrorCode::FileNotFound)
}

fn text<'a>(headers: &'a HeaderMap, name: &HeaderName) -> Option<&'a str> {
    headers.get(name)?.to_str().ok()
}

fn number(headers: &HeaderMap, name: &HeaderName) -> Result<u64, ErrorCode> {
    text(headers, name)
        .and_then(|value| value.parse().ok())
        .ok_or(ErrorCode::ValidationFailed)
}

fn is_part(headers: &HeaderMap) -> bool {
    text(headers, &CONTENT_TYPE) == Some(PART)
}

/// The name of the file in what a client says about it: pairs of a key and a value in
/// base64, with commas between them.
fn file_name(metadata: &str) -> Option<String> {
    let value = |wanted: &str| {
        metadata
            .split(',')
            .filter_map(|pair| pair.trim().split_once(' '))
            .find(|(key, _)| *key == wanted)
            .and_then(|(_, value)| METADATA.decode(value.trim()).ok())
            .and_then(|value| String::from_utf8(value).ok())
            .filter(|value| !value.trim().is_empty())
    };
    value("originalName").or_else(|| value("filename"))
}

/// `GET /api/uploads/:filename`: a file, for whoever knows its name. Whole or a part
/// of it, which players need to jump.
async fn serve_upload(
    State(server): State<Server>,
    PathValue(name): PathValue<String>,
    request: Request,
) -> Result<Response, Failed> {
    let file = server.app.uploaded_file(name).await?;
    let mut response = serve(request, &file.path, &file.content_type).await?;

    if !file.is_shown {
        let disposition = HeaderValue::from_str(&download_as(&file.name))
            .unwrap_or(HeaderValue::from_static("attachment"));
        response
            .headers_mut()
            .insert(CONTENT_DISPOSITION, disposition);
    }
    Ok(response)
}

/// A file somebody made, in a way that a browser never runs it.
pub(super) async fn serve(
    request: Request,
    path: &Path,
    content_type: &str,
) -> Result<Response, Failed> {
    // What a browser has cached never changes, so nobody has to ask whether it did.
    let mut question = Request::new(Body::empty());
    *question.method_mut() = if request.method() == Method::HEAD {
        Method::HEAD
    } else {
        Method::GET
    };
    if let Some(range) = request.headers().get(axum::http::header::RANGE) {
        question
            .headers_mut()
            .insert(axum::http::header::RANGE, range.clone());
    }

    let response = ServeFile::new(path)
        .try_call(question)
        .await
        .map_err(|error| match error.kind() {
            ErrorKind::NotFound => Failed::from(ErrorCode::FileNotFound),
            _ => Failure::Broken(format!("a file cannot be read: {error}")).into(),
        })?;
    if response.status() == StatusCode::NOT_FOUND {
        return Err(ErrorCode::FileNotFound.into());
    }

    let is_there = response.status().is_success();
    let mut response = response.map(Body::new);
    let headers = response.headers_mut();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_str(content_type)
            .unwrap_or(HeaderValue::from_static("application/octet-stream")),
    );
    if is_there {
        headers.insert(CACHE_CONTROL, FOREVER);
    }
    headers.insert(CONTENT_SECURITY_POLICY, FILE_POLICY);
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    Ok(response)
}

/// Makes a browser save the file under this name. Old ones only know the first form,
/// which is for ASCII.
fn download_as(name: &str) -> String {
    let mut encoded = String::new();
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-') {
            encoded.push(char::from(byte));
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    format!("attachment; filename=\"{encoded}\"; filename*=UTF-8''{encoded}")
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::ordinary("filename YS5wbmc=,filetype aW1hZ2UvcG5n", Some("a.png"))]
    #[case::without_padding("filename YS5wbmc", Some("a.png"))]
    #[case::the_other_key("originalName Yi5wbmc=,filename YS5wbmc=", Some("b.png"))]
    #[case::no_base64("filename ???", None)]
    #[case::blank("filename ICA=", None)]
    #[case::no_value("filename", None)]
    #[case::nothing("", None)]
    fn a_name_is_found_in_what_a_client_says(
        #[case] metadata: &str,
        #[case] expected: Option<&str>,
    ) {
        assert_eq!(file_name(metadata).as_deref(), expected);
    }

    #[test]
    fn a_name_cannot_leave_its_header() {
        assert_eq!(
            download_as("a\"\r\né.txt"),
            "attachment; filename=\"a%22%0D%0A%C3%A9.txt\"; filename*=UTF-8''a%22%0D%0A%C3%A9.txt"
        );
    }
}
