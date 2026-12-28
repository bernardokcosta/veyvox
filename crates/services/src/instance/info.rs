//! What anybody may know about the instance.

use serde::Serialize;
use veyvox_store::{StoreError, rusqlite::Connection};

use super::general::megabytes;
use crate::{App, Result};

/// `GET /instance/info`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceInfo {
    /// What it is called.
    pub name: String,
    /// The version that runs.
    pub version: String,
    /// The commit it was built from, if that is known.
    pub commit: Option<String>,
    /// Where its source is, which its licence asks for.
    pub source_code_url: String,
    /// Whether anybody can sign up.
    pub registration_open: bool,
    /// Whether everybody can create spaces.
    pub space_creation_open: bool,
    /// The largest sticker.
    pub max_sticker_size_mb: i64,
}

impl App {
    /// What anybody may know about the instance.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be read.
    pub async fn instance_info(&self) -> Result<InstanceInfo> {
        let settings = self.clone();
        let info = self
            .store
            .read(move |connection| read(connection, &settings))
            .await?;
        Ok(info)
    }
}

fn read(connection: &Connection, app: &App) -> Result<InstanceInfo, StoreError> {
    let release = &app.settings.release;
    let info = connection.query_row(
        "SELECT instance_name, registration_open, space_creation_open, max_sticker_size_bytes \
         FROM instance_settings",
        [],
        |row| {
            Ok(InstanceInfo {
                name: row.get(0)?,
                version: release.version.clone(),
                commit: release.commit.clone(),
                source_code_url: release.source_url.clone(),
                registration_open: row
                    .get::<_, Option<bool>>(1)?
                    .unwrap_or(app.settings.registration_open),
                space_creation_open: row.get(2)?,
                max_sticker_size_mb: megabytes(row.get(3)?, app.settings.max_sticker_size),
            })
        },
    )?;
    Ok(info)
}
