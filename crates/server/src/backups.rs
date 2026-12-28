//! Copies of the database, made while the server goes on. How they are named and which
//! ones stay is in [`veyvox_store::backups`].

use std::{path::PathBuf, process::Stdio, thread, time::Duration};

use tokio::{process::Command, sync::oneshot};
use veyvox_services::{Failure, Result};
use veyvox_store::backups::{Backups, Keep, Reason};

use crate::config::Config;

/// What a command of the operator has no business with.
const SECRETS: [&str; 2] = ["JWT_SECRET", "METRICS_TOKEN"];

/// What the operator decided about copies.
#[derive(Debug, Clone)]
pub struct BackupSettings {
    /// Where they are.
    pub directory: PathBuf,
    /// How many stay.
    pub keep: Keep,
    /// How often one is made, or `None` for only when somebody asks.
    pub every: Option<Duration>,
    /// A command that takes a copy elsewhere. It gets the path as its last argument.
    pub offsite: Option<String>,
}

impl BackupSettings {
    /// The copies there are.
    #[must_use]
    pub fn copies(&self) -> Backups {
        Backups::new(self.directory.clone(), self.keep)
    }

    /// Hands a copy to the command of the operator. If that fails, the copy is still
    /// where it was made, and the log has the reason.
    pub async fn take_away(self, path: PathBuf) {
        let Some(command) = self.offsite else {
            return;
        };

        let mut shell = Command::new("/bin/sh");
        shell
            .args(["-c", &format!("{command} \"$1\""), "sh"])
            .arg(path)
            .stdin(Stdio::null());
        for secret in SECRETS {
            shell.env_remove(secret);
        }
        match shell.output().await {
            Ok(output) if output.status.success() => {}
            Ok(output) => {
                let error = String::from_utf8_lossy(&output.stderr);
                tracing::error!(status = %output.status, ?error, "a backup was not taken elsewhere");
            }
            Err(error) => tracing::error!(%error, "a backup cannot be taken elsewhere"),
        }
    }
}

/// Makes a copy and deletes the oldest ones of its kind.
///
/// # Errors
///
/// Fails if it cannot be written. The older ones are all there then.
pub async fn make(config: &Config, reason: Reason) -> Result<PathBuf> {
    let (copies, database) = (config.backups.copies(), config.database.clone());
    let (done, made) = oneshot::channel();

    // A thread of its own, because reading a large database takes minutes. One that
    // the runtime knows would keep the server from ending meanwhile, and one of the
    // connections that read would be missing for everybody.
    thread::Builder::new()
        .name("backup".to_owned())
        .spawn(move || done.send(copies.make(&database, reason)))
        .map_err(|error| Failure::Broken(error.to_string()))?;
    let path = made
        .await
        .map_err(|_| Failure::Broken("the backup panicked".to_owned()))??;
    Ok(path)
}
