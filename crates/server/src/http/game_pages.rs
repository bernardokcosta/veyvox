//! The pages of games, which run in the browsers of people, and their pictures.

use std::{collections::BTreeSet, path::Path as FilePath};

use axum::{
    Router,
    body::{Body, Bytes},
    extract::{Path, Request, State},
    http::{
        HeaderMap, HeaderValue, StatusCode,
        header::{
            ACCESS_CONTROL_ALLOW_ORIGIN, CACHE_CONTROL, CONTENT_LENGTH, CONTENT_SECURITY_POLICY,
            CONTENT_TYPE, HOST, RANGE, X_CONTENT_TYPE_OPTIONS, X_FRAME_OPTIONS,
        },
    },
    response::Response,
    routing::get,
};
use futures_util::{StreamExt as _, stream};
use tokio::io::AsyncReadExt as _;
use veyvox_protocol::ErrorCode;

use super::{Failed, files};
use crate::Server;

const HTML: &str = "text/html; charset=utf-8";
const SCRIPT: &str = "application/javascript; charset=utf-8";
/// How a game talks to Veyvox. Every game finds it in its own folder, whatever it has there itself.
const MODULE_NAME: &str = "veyvox.js";
const MODULE: &str = include_str!("game_pages/veyvox.js");
/// Stands before every script of a game, which could otherwise connect to whom it wants and tell
/// the address of a player to others: browsers have no policy against that which works.
///
/// It is enough, because nothing but these scripts can run in the page, and every frame
/// it could make has another origin, which it cannot look into.
const NO_CONNECTIONS: &str =
    "delete globalThis.RTCPeerConnection;delete globalThis.webkitRTCPeerConnection;";
const STRICT: &str = "\"use strict\";";
/// How far into a script its first statement is looked for.
const START_OF_SCRIPT: u64 = 4096;

/// The files of games, which are for whoever has their address.
pub(super) fn routes() -> Router<Server> {
    Router::new()
        .route("/games/{game}/v/{version}/assets/{*path}", get(asset))
        .route("/games/{game}/icon", get(icon))
        .route("/games/{game}/cover", get(cover))
}

/// `GET /api/games/:gameId/v/:version/assets/*`: a page of a game and what belongs to
/// it. It is shown within the client, in a frame that has no origin of its own.
async fn asset(
    State(server): State<Server>,
    Path((game, version, path)): Path<(String, String, String)>,
    request: Request,
) -> Result<Response, Failed> {
    let file = server
        .app
        .game_asset(&game, &version, &path)
        .ok_or(ErrorCode::FileNotFound)?;
    let host = host_of(&request).map(str::to_owned);
    let kind = content_type(&path);
    let is_ours = path == MODULE_NAME;
    let mut response = if is_ours {
        module()
    } else {
        check_is_file(&file).await?;
        if kind == SCRIPT {
            script(request, &file).await?
        } else {
            files::serve(request, &file, kind).await?
        }
    };

    let folder = format!("/api/games/{game}/v/{version}/assets/");
    let policy = content_policy(
        host.as_deref(),
        &server.config.settings.public_origin,
        &folder,
    );
    let headers = response.headers_mut();
    headers.insert(
        CONTENT_SECURITY_POLICY,
        HeaderValue::from_str(&policy).map_err(|_| ErrorCode::InternalError)?,
    );
    headers.insert(X_FRAME_OPTIONS, HeaderValue::from_static("SAMEORIGIN"));
    headers.insert(ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
    // The address of anything else has the version in it, and ours changes with the server.
    if kind == HTML || is_ours {
        ask_again(headers);
    }
    Ok(response)
}

fn module() -> Response {
    let mut response = Response::new(Body::from(MODULE));
    let headers = response.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(SCRIPT));
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    response
}

/// A script with [`NO_CONNECTIONS`] before it, in the same line, so that the lines of
/// errors stay right.
async fn script(mut request: Request, path: &FilePath) -> Result<Response, Failed> {
    // Parts are counted in the file, not in what is sent.
    request.headers_mut().remove(RANGE);
    let before = if is_strict(&start_of(path).await?) {
        [STRICT, NO_CONNECTIONS].concat()
    } else {
        NO_CONNECTIONS.to_owned()
    };

    let mut response = files::serve(request, path, SCRIPT).await?;
    if response.status() != StatusCode::OK {
        return Ok(response);
    }
    let length = response
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|length| length.to_str().ok()?.parse::<usize>().ok());
    if let Some(length) = length {
        response
            .headers_mut()
            .insert(CONTENT_LENGTH, (length + before.len()).into());
    }
    Ok(response.map(|script| {
        let before = stream::once(async move { Ok(Bytes::from(before)) });
        Body::from_stream(before.chain(script.into_data_stream()))
    }))
}

async fn start_of(path: &FilePath) -> Result<Vec<u8>, Failed> {
    let mut start = Vec::new();
    let read = async {
        let file = tokio::fs::File::open(path).await?;
        file.take(START_OF_SCRIPT).read_to_end(&mut start).await
    };
    read.await.map_err(|_| ErrorCode::FileNotFound)?;
    Ok(start)
}

/// Whether a script asks for strict mode. It only counts as the first statement, which
/// it is not any more with something before it.
fn is_strict(script: &[u8]) -> bool {
    let mut rest = script.trim_ascii_start();
    loop {
        let end: &[u8] = match rest {
            [b'/', b'/', ..] => b"\n",
            [b'/', b'*', ..] => b"*/",
            _ => break,
        };
        let Some(at) = rest.windows(end.len()).position(|part| part == end) else {
            return false;
        };
        rest = rest[at + end.len()..].trim_ascii_start();
    }
    rest.starts_with(b"\"use strict\"") || rest.starts_with(b"'use strict'")
}

/// `GET /api/games/:gameId/icon`.
async fn icon(
    State(server): State<Server>,
    Path(game): Path<String>,
    request: Request,
) -> Result<Response, Failed> {
    picture(server.app.game_icon(&game), request).await
}

/// `GET /api/games/:gameId/cover`.
async fn cover(
    State(server): State<Server>,
    Path(game): Path<String>,
    request: Request,
) -> Result<Response, Failed> {
    picture(server.app.game_cover(&game), request).await
}

async fn picture(path: Option<std::path::PathBuf>, request: Request) -> Result<Response, Failed> {
    let path = path.ok_or(ErrorCode::FileNotFound)?;
    check_is_file(&path).await?;
    let kind = content_type(&path.to_string_lossy());
    let mut response = files::serve(request, &path, kind).await?;
    ask_again(response.headers_mut());
    Ok(response)
}

/// A game may name a file it does not have, or a directory.
async fn check_is_file(path: &FilePath) -> Result<(), Failed> {
    match tokio::fs::metadata(path).await {
        Ok(found) if found.is_file() => Ok(()),
        _ => Err(ErrorCode::FileNotFound.into()),
    }
}

fn ask_again(headers: &mut HeaderMap) {
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
}

/// The host the page was asked for at, if it can stand in a policy.
fn host_of(request: &Request) -> Option<&str> {
    let named = request
        .headers()
        .get(HOST)
        .and_then(|host| host.to_str().ok());
    let asked = request
        .uri()
        .authority()
        .map(axum::http::uri::Authority::as_str);
    named.or(asked).filter(|host| {
        !host.is_empty()
            && host
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b".-:[]".contains(&byte))
    })
}

/// What a page of a game may load: its own files, below `folder`, and nothing from the network
/// but pictures that this server has of people. In its folder [`NO_CONNECTIONS`] stands before
/// every script.
///
/// `'self'` means nothing in a frame without an origin, so the server is named: as it
/// was asked for, whether or not there is a proxy with a certificate before it, and as
/// its operator calls it, in case a proxy asks for it by another name.
fn content_policy(host: Option<&str>, public_origin: &str, folder: &str) -> String {
    let mut server: BTreeSet<_> = host
        .into_iter()
        .flat_map(|host| [format!("http://{host}"), format!("https://{host}")])
        .collect();
    server.insert(public_origin.to_owned());
    let server: Vec<_> = server.into_iter().collect();
    let folder: Vec<_> = server
        .iter()
        .map(|server| format!("{server}{folder}"))
        .collect();
    let folder = folder.join(" ");
    let server = server.join(" ");

    format!(
        "default-src 'none'; script-src {folder} 'wasm-unsafe-eval'; style-src {server} 'unsafe-inline'; \
         img-src {server} data: blob:; media-src {server} data: blob:; font-src {server} data:; \
         connect-src {folder}; worker-src blob:; object-src 'none'; base-uri {server}; form-action 'none'; \
         frame-ancestors 'self'"
    )
}

fn content_type(path: &str) -> &'static str {
    let (_, extension) = path.rsplit_once('.').unwrap_or_default();
    match extension.to_ascii_lowercase().as_str() {
        "html" | "htm" => HTML,
        "js" | "mjs" => SCRIPT,
        "css" => "text/css; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "txt" => "text/plain; charset=utf-8",
        "wasm" => "application/wasm",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        "wav" => "audio/wav",
        "opus" => "audio/opus",
        "flac" => "audio/flac",
        "aac" => "audio/aac",
        "m4a" => "audio/mp4",
        "webm" => "video/webm",
        "mp4" => "video/mp4",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use veyvox_protocol::games::PAGE_PROTOCOL;

    use super::*;

    #[test]
    fn a_page_may_load_only_what_is_on_this_server() {
        let policy = content_policy(
            Some("chat.example.com:8443"),
            "https://example.com",
            "/dice/",
        );

        assert!(policy.starts_with("default-src 'none'; "));
        assert!(policy.contains(
            "; script-src http://chat.example.com:8443/dice/ \
             https://chat.example.com:8443/dice/ https://example.com/dice/ 'wasm-unsafe-eval'; "
        ));
        assert!(policy.contains("; font-src http://chat.example.com:8443 "));
        assert!(policy.contains(
            "; connect-src http://chat.example.com:8443/dice/ \
             https://chat.example.com:8443/dice/ https://example.com/dice/; "
        ));
    }

    #[test]
    fn a_game_and_the_app_speak_the_same_version() {
        let version = format!("\nconst PROTOCOL = {PAGE_PROTOCOL};\n");
        assert!(MODULE.contains(&version));
    }

    #[test]
    fn a_host_that_says_more_than_its_name_is_not_repeated() {
        let ask = |host: &str| {
            Request::builder()
                .header(HOST, host)
                .body(axum::body::Body::empty())
                .unwrap()
        };

        assert_eq!(host_of(&ask("[::1]:3000")), Some("[::1]:3000"));
        assert_eq!(host_of(&ask("example.com; script-src *")), None);
        assert_eq!(host_of(&ask("")), None);
    }

    #[test]
    fn a_script_stays_strict_if_it_was() {
        for strict in [
            "'use strict';play()",
            "\"use strict\"\nplay()",
            "\n// Dice\n/* MIT *//* v1 */ 'use strict'; play()",
        ] {
            assert!(is_strict(strict.as_bytes()), "{strict}");
        }
        for sloppy in [
            "",
            "play()",
            "(function(){'use strict'})()",
            "// 'use strict'",
            "/* 'use strict'",
            "play();'use strict'",
        ] {
            assert!(!is_strict(sloppy.as_bytes()), "{sloppy}");
        }
    }

    #[test]
    fn a_file_has_the_type_of_its_name() {
        assert_eq!(content_type("web/INDEX.HTML"), HTML);
        assert_eq!(content_type("web/readme"), "application/octet-stream");
    }
}
