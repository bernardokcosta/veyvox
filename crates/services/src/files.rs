//! Files people uploaded, by name in one directory.

use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
};

use url::Url;
use veyvox_domain::ids::UserId;
use veyvox_protocol::ErrorCode;
use veyvox_store::{
    StoreError, Write,
    rusqlite::{self, Connection, OptionalExtension},
};

use crate::{App, Failure, Result, images, media};

/// The path files are served at.
const URL: &str = "/api/uploads/";
const MAX_NAME: usize = 255;

/// The directory of uploaded files.
#[derive(Debug, Clone)]
pub struct Files(Arc<Path>);

impl Files {
    pub(crate) fn new(directory: PathBuf) -> Self {
        Self(directory.into())
    }

    /// Where a file is, or `None` for a name that could lead out of the directory.
    #[must_use]
    pub fn path(&self, name: &str) -> Option<PathBuf> {
        is_safe_name(name).then(|| self.0.join(name))
    }

    /// The directory.
    #[must_use]
    pub fn directory(&self) -> &Path {
        &self.0
    }

    /// Deletes a file, if there is one with this name.
    pub(crate) fn remove(&self, name: &str) {
        let Some(path) = self.path(name) else {
            return;
        };
        match fs::remove_file(path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                tracing::warn!(%error, name, "a file cannot be deleted");
            }
            Ok(()) | Err(_) => {}
        }
    }
}

/// Whether a file could have this name on every system.
#[must_use]
pub fn is_safe_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let is_device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || matches!(stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT")), Some(rest)
            if rest.len() == 1 && rest != "0" && rest.bytes().all(|byte| byte.is_ascii_digit()));

    (1..=MAX_NAME).contains(&name.len())
        && name.starts_with(|first: char| first.is_ascii_alphanumeric())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        && !name.ends_with('.')
        && !is_device
}

/// The name of the small picture of a file.
#[must_use]
pub fn thumbnail_name(name: &str) -> String {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    format!("{stem}_thumb.webp")
}

/// The name in a stored value or URL of an upload.
#[must_use]
pub fn name_of(url: &str) -> &str {
    url.trim().strip_prefix(URL).unwrap_or_else(|| url.trim())
}

/// What a picture is for, which decides how large it stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picture {
    /// Of an account, a space, a group or a webhook.
    Avatar,
    /// Behind a profile or a space.
    Banner,
}

impl Picture {
    /// The widest it is ever shown, for sharp screens.
    const fn max_width(self) -> u32 {
        match self {
            Self::Avatar => 256,
            Self::Banner => 1280,
        }
    }
}

/// The address of a picture elsewhere, if `text` is one without a password in it.
fn is_web_address(text: &str) -> bool {
    Url::parse(text).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && url.username().is_empty()
            && url.password().is_none()
    })
}

/// Every picture an account, a space, a group or a webhook has.
const PICTURES: &str = "SELECT avatar AS name FROM users UNION ALL SELECT banner FROM users \
    UNION ALL SELECT icon FROM spaces UNION ALL SELECT banner FROM spaces \
    UNION ALL SELECT icon FROM dm_channels WHERE deleted_at IS NULL \
    UNION ALL SELECT avatar FROM webhooks UNION ALL SELECT avatar FROM webhook_messages";

/// Every file that belongs to something else.
const OTHER_FILES: &str = "SELECT filename AS name FROM attachments UNION ALL SELECT thumbnail_filename FROM attachments \
    UNION ALL SELECT filename FROM soundboard_sounds \
    UNION ALL SELECT filename FROM bookmark_attachments UNION ALL SELECT thumbnail_filename FROM bookmark_attachments";

/// Whether an account, a space, a group or a webhook has this picture.
pub(crate) fn is_picture(connection: &Connection, name: &str) -> rusqlite::Result<bool> {
    connection
        .prepare_cached(&format!(
            "SELECT EXISTS (SELECT 1 FROM ({PICTURES}) WHERE name = ?1)"
        ))?
        .query_row([name], |row| row.get(0))
}

/// Whether anything still shows this file.
///
/// # Errors
///
/// Fails if the database cannot be read.
pub fn is_referenced(connection: &Connection, name: &str) -> rusqlite::Result<bool> {
    connection
        .prepare_cached(&format!(
            "SELECT EXISTS (SELECT 1 FROM ({OTHER_FILES}) WHERE name = ?1)"
        ))?
        .query_row([name], |row| row.get(0))
        .and_then(|is_file| Ok(is_file || is_picture(connection, name)?))
}

/// A file somebody uploaded, for whoever wants to see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadedFile {
    /// Where it is.
    pub path: PathBuf,
    /// What it is, as far as its name says.
    pub content_type: String,
    /// What it was called where it came from.
    pub name: String,
    /// Whether browsers may show it. Others are only downloaded, and so are drawings
    /// in SVG, which can hold scripts.
    pub is_shown: bool,
}

/// Whether a browser may show a file of this type instead of saving it.
fn is_shown(content_type: &str) -> bool {
    const SHOWN: [&str; 3] = ["image/", "video/", "audio/"];

    SHOWN.iter().any(|kind| content_type.starts_with(kind)) && !content_type.contains("svg")
}

impl App {
    /// The uploaded file with this name.
    ///
    /// # Errors
    ///
    /// Refuses with `file_not_found` if there cannot be one. Whether there is, shows
    /// when it is opened.
    pub async fn uploaded_file(&self, name: String) -> Result<UploadedFile> {
        let path = self.files.path(&name).ok_or(ErrorCode::FileNotFound)?;
        let wanted = name.clone();
        let known = self
            .store
            .read(move |connection| {
                connection
                    .prepare_cached(
                        "SELECT mimetype, original_name FROM attachments WHERE filename = ?1 LIMIT 1",
                    )?
                    .query_row([wanted], |row| Ok((row.get(0)?, row.get(1)?)))
                    .optional()
                    .map_err(Failure::from)
            })
            .await?;

        let (content_type, name): (String, String) =
            known.unwrap_or_else(|| (media::content_type(&name).to_owned(), name));
        Ok(UploadedFile {
            is_shown: is_shown(&content_type),
            path,
            content_type,
            name,
        })
    }

    /// Makes a picture of what somebody sent for one: an address elsewhere, or a file
    /// they uploaded and used for nothing yet. Returns what to store. `old` is what
    /// is stored now; whoever replaces it passes it to [`App::discard_files`] after.
    ///
    /// # Errors
    ///
    /// Refuses anything else with `invalid`.
    pub fn claim_picture(
        &self,
        write: &mut Write<'_>,
        user_id: UserId,
        kind: Picture,
        sent: Option<&str>,
        old: Option<&str>,
        invalid: ErrorCode,
    ) -> Result<Option<String>> {
        let Some(sent) = sent.map(name_of).filter(|sent| !sent.is_empty()) else {
            return Ok(None);
        };
        if old.map(name_of) == Some(sent) || is_web_address(sent) {
            return Ok(Some(sent.to_owned()));
        }
        if !is_safe_name(sent) || is_picture(write, sent)? {
            return Err(invalid.into());
        }

        // A picture is no attachment any more: cleaning those up must not take it.
        let small: Option<String> = write
            .query_row(
                "DELETE FROM attachments WHERE filename = ?1 AND uploader_id = ?2 AND message_id IS NULL \
                 RETURNING thumbnail_filename",
                (sent, user_id),
                |row| row.get(0),
            )
            .optional()?
            .ok_or(invalid)?;
        self.discard_files(write, small)?;

        if let Some(path) = self.files.path(sent) {
            let app = self.clone();
            write.after_commit(move || {
                let media = app.media.clone();
                app.runtime.spawn(async move {
                    if let Err(failure) = media
                        .work(move || images::shrink(&path, kind.max_width()))
                        .await
                    {
                        tracing::warn!(%failure, "a picture stays as large as it is");
                    }
                });
            });
        }
        Ok(Some(sent.to_owned()))
    }

    /// Deletes these files and their small pictures once the change is stored, unless
    /// something else still shows them.
    ///
    /// # Errors
    ///
    /// Fails if the database cannot be read.
    pub fn discard_files(
        &self,
        write: &mut Write<'_>,
        names: impl IntoIterator<Item = String>,
    ) -> Result<(), StoreError> {
        let mut unused = BTreeSet::new();
        for name in names {
            let name = name_of(&name).to_owned();
            for name in [thumbnail_name(&name), name] {
                if is_safe_name(&name) && !is_referenced(write, &name)? {
                    unused.insert(name);
                }
            }
        }
        if unused.is_empty() {
            return Ok(());
        }

        let app = self.clone();
        write.after_commit(move || {
            let files = app.files.clone();
            app.runtime.spawn_blocking(move || {
                for name in &unused {
                    files.remove(name);
                }
            });
        });
        Ok(())
    }
}

impl App {
    /// The same as [`App::discard_files`] for as many as a space can have. Looking for
    /// what still shows them takes long then, so nothing waits for it: it happens once
    /// the change is stored, for all of them at once.
    pub fn discard_many_files(&self, write: &mut Write<'_>, names: Vec<String>) {
        if names.is_empty() {
            return;
        }

        let app = self.clone();
        write.after_commit(move || {
            let runtime = app.runtime.clone();
            runtime.spawn(async move {
                let unused = app
                    .store
                    .read(move |connection| unused_files(connection, &names))
                    .await;
                match unused {
                    Ok(unused) => {
                        let files = app.files.clone();
                        app.runtime.spawn_blocking(move || {
                            for name in &unused {
                                files.remove(name);
                            }
                        });
                    }
                    Err(error) => tracing::warn!(%error, "files nobody uses are left over"),
                }
            });
        });
    }
}

/// Those of the files and of their small pictures that nothing shows.
fn unused_files(connection: &Connection, names: &[String]) -> Result<Vec<String>, StoreError> {
    let names: BTreeSet<_> = names
        .iter()
        .flat_map(|name| [thumbnail_name(name_of(name)), name_of(name).to_owned()])
        .filter(|name| is_safe_name(name))
        .collect();
    let unused = connection
        .prepare_cached(&format!(
            "SELECT value FROM json_each(?1) WHERE value NOT IN \
             (SELECT name FROM ({PICTURES} UNION ALL {OTHER_FILES}) WHERE name IS NOT NULL)"
        ))?
        .query_map([serde_json::json!(names).to_string()], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(unused)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::ordinary("a1-b_2.png", true)]
    #[case::parent("..", false)]
    #[case::hidden(".env", false)]
    #[case::elsewhere("a/b.png", false)]
    #[case::elsewhere_on_windows("a\\b.png", false)]
    #[case::a_device("nul.txt", false)]
    #[case::a_port("COM1", false)]
    #[case::nearly_a_port("com10.png", true)]
    #[case::ends_with_a_dot("a.", false)]
    #[case::empty("", false)]
    fn only_a_plain_name_is_safe(#[case] name: &str, #[case] expected: bool) {
        assert_eq!(is_safe_name(name), expected);
    }

    #[rstest]
    #[case("image/png", true)]
    #[case("video/mp4", true)]
    #[case("image/svg+xml", false)]
    #[case("text/html", false)]
    #[case("application/pdf", false)]
    fn only_what_cannot_run_is_shown(#[case] content_type: &str, #[case] expected: bool) {
        assert_eq!(is_shown(content_type), expected);
    }

    #[test]
    fn a_stored_value_is_a_name_or_a_url() {
        assert_eq!(name_of("/api/uploads/a.png"), "a.png");
        assert_eq!(name_of(" a.png "), "a.png");
    }
}
