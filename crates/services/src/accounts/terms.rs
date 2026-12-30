//! What people accept before they use the server.

use veyvox_domain::ids::UserId;
use veyvox_protocol::{ErrorCode, ServerTerms, Terms, TermsState};
use veyvox_store::{
    StoreError,
    rusqlite::{Connection, OptionalExtension, params},
};

use crate::{App, Result, clock};

/// The revision of the terms of the server, or 0 while it has none.
const REVISION: &str = "SELECT iif(terms_of_use IS NULL AND privacy_policy IS NULL, 0, terms_revision) \
    FROM instance_settings";

impl App {
    /// The terms that the server has besides those of Veyvox.
    ///
    /// # Errors
    ///
    /// Fails if they cannot be read.
    pub async fn server_terms(&self) -> Result<ServerTerms> {
        let terms = self
            .store
            .read(|connection| {
                let revision = server_revision(connection)?;
                let terms = connection.query_row(
                    "SELECT terms_of_use, privacy_policy FROM instance_settings",
                    [],
                    |row| {
                        Ok(ServerTerms {
                            revision,
                            terms_of_use: row.get(0)?,
                            privacy_policy: row.get(1)?,
                        })
                    },
                )?;
                Ok::<_, StoreError>(terms)
            })
            .await?;
        Ok(terms)
    }

    /// Keeps that somebody accepted the terms.
    ///
    /// # Errors
    ///
    /// Refuses with `terms_not_accepted`, or with `terms_changed` if the server has others
    /// by now.
    pub async fn accept_terms(&self, user_id: UserId, accepted: Terms) -> Result<()> {
        self.store
            .write(move |write| {
                check(write, accepted)?;
                keep(write, user_id, accepted)?;
                Ok(())
            })
            .await
    }
}

/// Refuses who did not accept what there is to accept now.
pub(super) fn check(connection: &Connection, accepted: Terms) -> Result<()> {
    if accepted.veyvox == 0 {
        return Err(ErrorCode::TermsNotAccepted.into());
    }
    if accepted.server != server_revision(connection)? {
        return Err(ErrorCode::TermsChanged.into());
    }
    Ok(())
}

pub(super) fn keep(
    connection: &Connection,
    user_id: UserId,
    accepted: Terms,
) -> Result<(), StoreError> {
    connection.execute(
        "INSERT OR REPLACE INTO accepted_terms (user_id, veyvox_version, server_revision, accepted_at) \
         VALUES (?1, ?2, ?3, ?4)",
        params![user_id, accepted.veyvox, accepted.server, clock::now()],
    )?;
    Ok(())
}

/// How far an account is with them.
pub(crate) fn state(connection: &Connection, user_id: UserId) -> Result<TermsState, StoreError> {
    let accepted = connection
        .prepare_cached(
            "SELECT veyvox_version, server_revision FROM accepted_terms WHERE user_id = ?1",
        )?
        .query_row([user_id], |row| {
            Ok(Terms {
                veyvox: row.get(0)?,
                server: row.get(1)?,
            })
        })
        .optional()?;
    Ok(TermsState {
        accepted: accepted.unwrap_or_default(),
        server_revision: server_revision(connection)?,
    })
}

pub(crate) fn server_revision(connection: &Connection) -> Result<u32, StoreError> {
    let revision = connection
        .prepare_cached(REVISION)?
        .query_row([], |row| row.get(0))?;
    Ok(revision)
}
