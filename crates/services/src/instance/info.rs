//! What anybody may know about the instance.

use veyvox_protocol::{InstanceInfo, PROTOCOL};
use veyvox_store::{StoreError, rusqlite::Connection};

use super::general::megabytes;
use crate::{App, Result, accounts::terms::server_revision};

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
    let terms_revision = server_revision(connection)?;
    let info = connection.query_row(
        "SELECT instance_name, registration_open, space_creation_open, max_sticker_size_bytes \
         FROM instance_settings",
        [],
        |row| {
            Ok(InstanceInfo {
                name: row.get(0)?,
                version: release.version.clone(),
                protocol: PROTOCOL,
                commit: release.commit.clone(),
                source_code_url: release.source_url.clone(),
                registration_open: row
                    .get::<_, Option<bool>>(1)?
                    .unwrap_or(app.settings.registration_open),
                space_creation_open: row.get(2)?,
                max_sticker_size_mb: megabytes(row.get(3)?, app.settings.max_sticker_size),
                terms_revision,
            })
        },
    )?;
    Ok(info)
}
