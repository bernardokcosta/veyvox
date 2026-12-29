//! Takes over what somebody had in the app before this one, which was not written in Rust. It
//! had the same name and key, so Android puts this one in its place and leaves its files.

use std::{fs, io, path::Path};

use veyvox_client::Origin;
use veyvox_java::{Question, bridge};
use veyvox_native::files::Files;
use veyvox_old_app::{OldApp, OldAppError};
use veyvox_ui::{Adopted, Device, adopt as adopted, is_new};

use crate::secrets;

/// Where a `WebView` keeps everything, beside the folder of the app.
const WEB_VIEW: &str = "app_webview";

/// Takes everything over at the first start. Reads files, so before there is a window.
pub(crate) fn adopt(files: &Files, folder: &Path) {
    if !is_new(|name| files.read(name)) {
        return;
    }
    let Some(web_view) = folder.parent().map(|data| data.join(WEB_VIEW)) else {
        return;
    };
    let server = bridge::ask::<Option<String>>(&Question::OldServer).flatten();
    match OldApp::of_phone(&web_view, &server.unwrap_or_default()) {
        Ok(old) => take_over(files, &old),
        Err(OldAppError::Missing) => return,
        Err(error) => {
            // It stays, for a version that can read it.
            tracing::warn!(%error, "nothing is taken over from the app before this one");
            return;
        }
    }
    // The session is there, and pages that nobody opens any more.
    if let Err(error) = fs::remove_dir_all(&web_view)
        && error.kind() != io::ErrorKind::NotFound
    {
        tracing::warn!(%error, "what the app before this one kept stays");
    }
}

fn take_over(files: &Files, old: &OldApp) {
    let Ok(server) = old.server.parse::<Origin>() else {
        return;
    };
    let Adopted { texts, session } = adopted(&server, &old.pages, None, Device::Other);
    if let Some(token) = session {
        secrets::keep(&server.to_string(), Some(&token));
    }
    for (name, text) in texts {
        files.write(&name, text);
    }
    files.finish();
    tracing::info!("the app before this one is taken over");
}
